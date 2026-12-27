//! The questions a project is asked once, and saving their answers.

use std::{
    collections::BTreeMap, env, fs, io, path::Path, process::Command, thread, time::Duration,
};

use serde_json::{Map, Value, json};

use crate::{
    database,
    project::{self, Who},
    round::{
        ALONE, Answers, Here, Lookups, Outcome, Outside, Question, REVIEWERS, SETUP_NAMES, Setup,
        choices,
    },
};

/// What a code host is called here and in the settings.
const HOSTS: [(&str, &str); 4] = [
    ("GitHub", "github"),
    ("GitLab", "gitlab"),
    ("Forgejo", "forgejo"),
    ("None", "none"),
];

pub const TIERS: [&str; 3] = ["flagship", "balanced", "cheap"];
pub const LOOKUP: Duration = Duration::from_secs(30);

/// Longer than this and Claude's ten minutes for the whole command run out.
const REVIEW: Duration = Duration::from_secs(570);

/// Run one of the plugin's scripts and read the JSON it prints.
pub fn run_script(
    folder: &Path,
    name: &str,
    args: &[&str],
    input: Option<&str>,
    limit: Duration,
) -> Value {
    // the program sits in database/target/release of the plugin
    let program = env::current_exe().unwrap_or_default();
    let root = program.ancestors().nth(4).unwrap_or(Path::new("."));
    let mut command = Command::new("node");
    command
        .arg(root.join("cadence-core/bin").join(name))
        .args(args)
        .current_dir(folder);
    let none = json!({"ok": false, "reason": "internal", "detail": "the lookup gave no answer"});
    match project::within(&mut command, input, limit) {
        Ok(Some(run)) => serde_json::from_slice(&run.stdout).unwrap_or(none),
        Ok(None) => json!({"ok": false, "reason": "transport"}),
        Err(_) => none,
    }
}

/// A setting as config.mjs has it for the project: its own, else the one for all projects.
pub fn setting(outside: &Outside, project: &Path, key: &str) -> Option<String> {
    let found = (outside.script)(project, "config.mjs", &["get", key], None);
    let set = found["values"][key].as_str().filter(|set| !set.is_empty());
    set.map(str::to_owned)
}

/// One call of review-provider.mjs, with the key file the settings file names.
pub fn provider(folder: &Path, settings: &Path, args: &[&str], input: Option<&str>) -> Value {
    let settings = read_settings(settings).unwrap_or_default();
    let key_file = settings["review"]["key_file"]
        .as_str()
        .filter(|file| !file.is_empty());
    let mut args = args.to_vec();
    if let Some(file) = key_file {
        args.extend(["--key-file", file]);
    }
    let limit = if input.is_some() { REVIEW } else { LOOKUP };
    run_script(folder, "review-provider.mjs", &args, input, limit)
}

/// Ask review-provider.mjs one thing about every reviewer at once.
pub fn ask_providers(folder: &Path, settings: &Path, call: &str) -> Lookups {
    let ask = |name: &str| provider(folder, settings, &[call, "--provider", name], None);
    thread::scope(|scope| {
        let asked = REVIEWERS.map(|name| (name, scope.spawn(move || ask(name))));
        asked
            .into_iter()
            .map(|(name, answer)| (name, answer.join().expect("a lookup doesn't panic")))
            .collect()
    })
}

/// The settings file's JSON, null when there is none, or why it can't be read.
fn read_settings(file: &Path) -> Result<Value, String> {
    let why = |error: String| {
        let file = file.display();
        format!("config layer {file} failed to parse and was skipped: {error}")
    };
    match fs::read(file) {
        Ok(text) => serde_json::from_slice(&text).map_err(|error| why(error.to_string())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Value::Null),
        Err(error) => Err(why(error.to_string())),
    }
}

/// Why a reviewer gave nothing back, in a few words.
pub fn why_missing(lookup: &Value) -> String {
    let detail = &lookup["detail"];
    let status = &detail["status"];
    let body = detail["body"].as_str().unwrap_or_default();
    match lookup["reason"].as_str() {
        _ if lookup["ok"] == true => "it offers no model Cadence knows".to_owned(),
        Some("no-key") => "no key".to_owned(),
        Some("transport") => "no connection".to_owned(),
        Some("http") if *status == 401 || *status == 403 => "the key was refused".to_owned(),
        Some("http") if *status == 400 && body.contains("API_KEY_INVALID") => {
            "the key was refused".to_owned()
        }
        Some("http") => format!("it answered {status}: {body}"),
        _ => detail
            .as_str()
            .map_or_else(|| detail.to_string(), str::to_owned),
    }
}

/// The first model of each tier, and the first flagship that takes high effort when there is one.
fn choose_models(models: &[Value]) -> Vec<String> {
    let choose = |tier: &&str| {
        let fits = |model: &&Value| model["tier"] == *tier;
        let strong = models
            .iter()
            .filter(fits)
            .find(|model| *tier == "flagship" && model["high_effort"] == true);
        let model = strong.or_else(|| models.iter().find(fits))?;
        Some(format!("{tier} {}", model["id"].as_str()?))
    };
    TIERS.iter().filter_map(choose).collect()
}

/// The question about the reviewers that answered, and why each of the others didn't.
fn reviewers_from(lookups: &Lookups) -> (Option<Question>, Vec<String>) {
    let mut listed = Vec::new();
    let mut missing = Vec::new();
    for (name, lookup) in lookups {
        let models = lookup["models"].as_array().filter(|_| lookup["ok"] == true);
        let models = models.map_or_else(Vec::new, |models| choose_models(models));
        if models.is_empty() {
            missing.push(format!("{name} can't review: {}", why_missing(lookup)));
        } else {
            listed.push(format!("{name} - {}", models.join(", ")));
        }
    }
    let question = (!listed.is_empty()).then(|| {
        let mut all = listed.clone();
        all.push(ALONE.to_owned());
        Question {
            choices: Some(all),
            several: true,
            none: Some(ALONE),
            recommended: Some(listed),
            reasons: Some("You set up a key for each of these, and a model from another company can catch what Claude misses.".into()),
            downside: Some("Every review costs money on your account there, and your code goes to that company.".into()),
            ..Question::new("Reviewers", "Which outside models should review your work beside Claude?")
        }
    });
    (question, missing)
}

/// Letters, digits and the given marks, and at least one of them.
fn is_word(text: &str, marks: &str) -> bool {
    let is_allowed = |c: char| c.is_ascii_alphanumeric() || marks.contains(c);
    !text.is_empty() && text.chars().all(is_allowed)
}

/// The same rule review-provider.mjs holds a model's name to.
fn is_model_id(id: &str) -> bool {
    let is_part =
        |part: &str| is_word(part, "._:-") && part.starts_with(|c: char| c.is_ascii_alphanumeric());
    id.len() <= 128 && id.split('/').count() <= 2 && id.split('/').all(is_part)
}

/// The reviewers picked and the models each was shown with.
fn read_reviewers(answer: &str) -> Result<Value, String> {
    let picks: Vec<&str> = answer.split(';').map(str::trim).collect();
    if picks.len() > 1 && picks.contains(&ALONE) {
        return Err(format!("\"{ALONE}\" can't go with another choice"));
    }
    let mut settings = json!({});
    let mut reviewers = vec!["claude-subagent"];
    for pick in picks.into_iter().filter(|pick| *pick != ALONE) {
        let mut parts = pick.split(" - ");
        let name = parts.next().unwrap_or_default();
        if !REVIEWERS.contains(&name) {
            return Err(format!("\"{pick}\" isn't a reviewer Cadence knows"));
        }
        reviewers.push(name);
        for model in parts.next().unwrap_or_default().split(", ") {
            let mut words = model.split(' ');
            match (words.next(), words.next()) {
                (Some(tier), Some(id)) if TIERS.contains(&tier) && is_model_id(id) => {
                    settings[format!("review.providers.{name}.tiers.{tier}")] = id.into();
                }
                _ => {
                    return Err(format!(
                        "\"{pick}\" doesn't name its models the way the choice did"
                    ));
                }
            }
        }
    }
    settings["review.reviewers"] = json!(reviewers);
    Ok(settings)
}

/// A settings file that can't be read can hide where the keys are.
fn has_no_keys(here: &Here) -> bool {
    let keys = (here.outside.reviewers)("key-check");
    read_settings(here.outside.settings).is_ok()
        && keys.iter().all(|(_, key)| key["has_key"] == false)
}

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
        !settings.contains_key("review.reviewers") && !changes.contains_key("review.reviewers");
    if is_open && has_no_keys(here) {
        let next = json!({"review.reviewers": ["claude-subagent"]});
        keep(&mut changes, "Reviewers", ALONE, next);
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
        "Reviewers" => read_reviewers(answer),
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
    let is_part =
        |part: &str| is_word(part, "._-") && !part.starts_with('-') && ![".", ".."].contains(&part);
    slug.len() <= 200 && slug.contains('/') && slug.split('/').all(is_part)
}

/// A host name, or host:port.
fn is_forge_host(host: &str) -> bool {
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    let is_label =
        |label: &str| is_word(label, "-") && !label.starts_with('-') && !label.ends_with('-');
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
        downside: Some(downside.into()),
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
        downside: Some("Writing and running them takes time and tokens.".into()),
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
    let mut lookups = Vec::new();
    if can_ask("Reviewers", is_unset("review.reviewers")) && !here.is_line {
        lookups = (here.outside.reviewers)("detect-models");
    }
    let (reviewers, mut missing) = reviewers_from(&lookups);
    let mut questions: Vec<Question> = reviewers.into_iter().collect();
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
        questions.extend(who_questions(who).filter(|question| can_ask(&question.name, true)));
    }
    if can_ask("Tests", is_unset("testing.write_tests")) {
        questions.push(tests_question());
    }
    let questions = questions
        .into_iter()
        .map(|question| match refused.get(question.name.as_str()) {
            Some(why) => question.asked_again(why),
            None => question,
        })
        .collect();
    missing.extend(read_settings(here.outside.settings).err());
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
