//! The questions a project is asked once, and saving their answers.

use std::{
    collections::BTreeMap, env, fmt, fs, io, mem, path::Path, process::Command, time::Duration,
};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    database::{Save, SaveError},
    look::{Finding, Review, Unavailable},
    outside::ToReview,
    program::{at_once, within},
    project,
    repository::{Repository, Who, WhoPart},
    round::{
        Answers, FIX_IT, Here, Lookups, Outcome, Outside, Question, Refusal, SETUP_NAMES, Setup,
        choices,
    },
    settings::{
        ALONE, CodeHost, Model, ModelId, OutsideReviewer, Reviewer, Settings, Tier, is_word,
    },
    text::BranchName,
};

const HOSTS: [&str; 4] = ["GitHub", "GitLab", "Forgejo", "None"];

pub const LOOKUP: Duration = Duration::from_secs(30);

/// Longer than this and Claude's ten minutes for the whole command run out.
pub const REVIEW: Duration = Duration::from_secs(570);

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
    match within(&mut command, input, limit) {
        Ok(Some(run)) => serde_json::from_slice(&run.stdout).unwrap_or(none),
        Ok(None) => json!({"ok": false, "reason": "transport"}),
        Err(_) => none,
    }
}

/// A config file of Cadence's couldn't be read, so nobody knows what it sets.
#[derive(Debug)]
pub struct ConfigUnreadable {
    file: String,
    reason: String,
}

impl fmt::Display for ConfigUnreadable {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "can't read {}: {}", self.file, self.reason)
    }
}

impl From<ConfigUnreadable> for Refusal {
    fn from(error: ConfigUnreadable) -> Self {
        Self::new("config", error.to_string(), FIX_IT)
    }
}

/// The branch the config names as main: the project's own, else the one for all projects. None when neither does.
pub fn base_branch(
    outside: &Outside,
    project: &Path,
) -> Result<Option<BranchName>, ConfigUnreadable> {
    let key = "git.base_branch";
    let found = (outside.script)(project, "config.mjs", &["get", key], None);
    if found["ok"] != true {
        return Err(ConfigUnreadable {
            file: "Cadence's config".to_owned(),
            reason: why_missing(&found),
        });
    }
    if let Some(file) = found["unreadable"][0].as_str() {
        // config.mjs gives the reason in a sentence of its own
        let start = format!("config layer {file} failed to parse and was skipped: ");
        let warnings = found["warnings"].as_array().into_iter().flatten();
        let mut reasons = warnings.filter_map(|warning| warning.as_str()?.strip_prefix(&start));
        return Err(ConfigUnreadable {
            file: file.to_owned(),
            reason: reasons.next().unwrap_or_default().to_owned(),
        });
    }
    Ok(found["values"][key].as_str().and_then(BranchName::new))
}

/// One call of review-provider.mjs, with the key file the config file names.
pub fn provider(folder: &Path, config: &Path, args: &[&str], input: Option<&str>) -> Value {
    // a config file nobody can read is told with the setup questions, and the keys can still be elsewhere
    let key_file = key_file(config).ok().flatten();
    let mut args = args.to_vec();
    if let Some(file) = &key_file {
        args.extend(["--key-file", file]);
    }
    let limit = if input.is_some() { REVIEW } else { LOOKUP };
    run_script(folder, "review-provider.mjs", &args, input, limit)
}

/// Ask review-provider.mjs one thing about every reviewer at once.
pub fn ask_providers(folder: &Path, config: &Path, call: &str) -> Lookups {
    let ask = |name: &str| provider(folder, config, &[call, "--provider", name], None);
    at_once(&Reviewer::OUTSIDE, |&reviewer| {
        (reviewer, ask(reviewer.name()))
    })
}

/// A finding as review-provider.mjs prints it.
#[derive(Deserialize)]
struct Printed {
    file: String,
    line: i64,
    claim: String,
    failure_scenario: String,
}

/// Have an outside model review something.
pub fn review(folder: &Path, config: &Path, ask: &ToReview) -> Result<Review, Unavailable> {
    let (by, model) = (ask.by, ask.model.as_str());
    let mut args = vec!["review", "--provider", by.name(), "--model", model];
    if let Some(effort) = ask.effort {
        args.extend(["--effort", effort]);
    }
    let answer = provider(folder, config, &args, Some(ask.work));
    let unavailable = |why| Unavailable { by, why };
    if answer["ok"] != true {
        return Err(unavailable(why_missing(&answer)));
    }
    let printed = Vec::<Printed>::deserialize(&answer["findings"]);
    let printed = printed.map_err(|error| unavailable(error.to_string()))?;
    let findings = printed.into_iter().map(|one| Finding {
        place: format!("{}:{}", one.file, one.line),
        what: one.claim,
        fails: one.failure_scenario,
        rule: None,
        verdict: None,
    });
    Ok(Review {
        by,
        findings: findings.collect(),
    })
}

/// The key file Cadence's config file names, if it does, or why that file can't be read.
fn key_file(config: &Path) -> Result<Option<String>, String> {
    let why = |error: String| {
        let config = config.display();
        format!("config layer {config} failed to parse and was skipped: {error}")
    };
    let text = match fs::read(config) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(why(error.to_string())),
    };
    let config: Value = serde_json::from_slice(&text).map_err(|error| why(error.to_string()))?;
    let file = config["review"]["key_file"].as_str();
    Ok(file.filter(|file| !file.is_empty()).map(str::to_owned))
}

/// Why a reviewer gave nothing back, in a few words.
fn why_missing(lookup: &Value) -> String {
    let detail = &lookup["detail"];
    let status = &detail["status"];
    let body = detail["body"].as_str().unwrap_or_default();
    match lookup["reason"].as_str() {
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

/// One model as review-provider.mjs lists it. The tier is None for a model Cadence doesn't know.
#[derive(Deserialize)]
struct Offered {
    id: ModelId,
    tier: Option<Tier>,
    high_effort: Option<bool>,
}

/// The models a reviewer would review with, or why it can't.
fn models_of(lookup: &Value) -> Result<Vec<Model>, String> {
    if lookup["ok"] != true {
        return Err(why_missing(lookup));
    }
    let offered = Vec::<Offered>::deserialize(&lookup["models"]);
    let models = choose_models(&offered.map_err(|error| error.to_string())?);
    if models.is_empty() {
        return Err("it offers no model Cadence knows".to_owned());
    }
    Ok(models)
}

/// The first model of each tier, and the first flagship that takes high effort when there is one.
fn choose_models(offered: &[Offered]) -> Vec<Model> {
    let choose = |&tier: &Tier| {
        let fits = |model: &&Offered| model.tier == Some(tier);
        let is_strong = |model: &&Offered| fits(model) && model.high_effort == Some(true);
        let strong = offered
            .iter()
            .find(|model| tier == Tier::Flagship && is_strong(model));
        let model = strong.or_else(|| offered.iter().find(fits))?;
        Some(Model {
            tier,
            id: model.id.clone(),
        })
    };
    Tier::ALL.iter().filter_map(choose).collect()
}

/// The question about the reviewers that answered, and why each of the others didn't.
fn reviewers_from(lookups: &Lookups) -> (Option<Question>, Vec<String>) {
    let mut listed = Vec::new();
    let mut missing = Vec::new();
    for (name, lookup) in lookups {
        match models_of(lookup) {
            Ok(models) => listed.push(
                OutsideReviewer {
                    name: *name,
                    models,
                }
                .to_string(),
            ),
            Err(why) => missing.push(format!("{} can't review: {why}", name.name())),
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

/// The reviewers picked and the models each was shown with. None of them is Claude alone.
fn read_reviewers(answer: &str) -> Result<Vec<OutsideReviewer>, String> {
    let picks: Vec<&str> = answer.split(';').map(str::trim).collect();
    if picks == [ALONE] {
        return Ok(Vec::new());
    }
    if picks.contains(&ALONE) {
        return Err(format!("\"{ALONE}\" can't go with another choice"));
    }
    picks.into_iter().map(OutsideReviewer::read).collect()
}

/// A config file that can't be read can hide where the keys are.
fn has_no_keys(here: &Here) -> bool {
    let keys = (here.outside.reviewers)("key-check");
    key_file(here.outside.settings).is_ok() && keys.iter().all(|(_, key)| key["has_key"] == false)
}

/// Why a refused answer was refused, by the question's name.
type Refused = BTreeMap<&'static str, String>;

/// One round's answers on their way to the database.
#[derive(Default)]
struct Saving {
    /// The settings as they were before this round.
    was: Settings,
    answered: Settings,
    refused: Refused,
    /// What to tell the user about it.
    saved: Vec<String>,
}

impl Saving {
    fn keep(&mut self, name: &str, shown: &str, answered: Settings) {
        // every answer comes back each round, so only a new one is told
        if answered.clone().over(self.was.clone()) != self.was {
            self.saved.push(format!("Saved {name}: {shown}"));
        }
        self.answered = answered.over(mem::take(&mut self.answered));
    }

    /// The settings with this round's answers in them.
    fn now(&self) -> Settings {
        self.answered.clone().over(self.was.clone())
    }
}

/// Save the setup answers, then work out which setup questions are left.
pub fn set_up(here: &Here, settings: &Settings, given: Option<&Answers>) -> Outcome<Setup> {
    let repository = Repository::at(here.outside.folder)?;
    let address = match &repository {
        Some(repository) => repository.address()?,
        None => None,
    };
    let address = address.unwrap_or_default();
    let who = || match &repository {
        Some(repository) => (here.outside.who)(repository),
        None => Ok(None),
    };
    let Some(answers) = given else {
        let (answers, refused) = (Answers::new(), Refused::new());
        return Ok(open(here, settings, &answers, &refused, &address, who()?));
    };
    let mut saving = Saving {
        was: settings.clone(),
        ..Saving::default()
    };
    let settings = save(here, &mut saving, answers, &address)?;
    if let Some(repository) = &repository {
        save_who(repository, &mut saving, answers);
    }
    let left = open(here, &settings, answers, &saving.refused, &address, who()?);
    Ok(Setup {
        saved: saving.saved,
        ..left
    })
}

/// Save the answers and what needs no question. A refused answer doesn't stop the rest.
fn save(
    here: &Here,
    saving: &mut Saving,
    answers: &Answers,
    address: &str,
) -> Result<Settings, SaveError> {
    for name in SETUP_NAMES {
        let Some(answer) = answers.get(name) else {
            continue;
        };
        match read(name, answer, address, saving.now().host.as_ref()) {
            Ok(answered) => saving.keep(name, answer, answered),
            Err(why) => {
                saving.refused.insert(name, format!("{why}."));
            }
        }
    }
    if saving.now().reviewers.is_none() && has_no_keys(here) {
        let alone = Settings {
            reviewers: Some(Vec::new()),
            ..Settings::default()
        };
        saving.keep("Reviewers", ALONE, alone);
    }
    if saving.now().host.is_none()
        && let Some(label) = project::origin(address).forge()
    {
        let named = Settings {
            host: host_named(label, address, None),
            ..Settings::default()
        };
        saving.keep("Code host", label, named);
    }
    let answered = mem::take(&mut saving.answered);
    here.change(|project, db| {
        project.settings = answered.over(project.settings.clone());
        project.save(db)?;
        Ok(project.settings.clone())
    })
}

fn who_question(part: WhoPart) -> &'static str {
    match part {
        WhoPart::Name => "Git name",
        WhoPart::Email => "Git email",
    }
}

/// Git keeps the name and email of who commits, not the settings.
fn save_who(repository: &Repository, saving: &mut Saving, answers: &Answers) {
    for part in WhoPart::ALL {
        let name = who_question(part);
        let Some(answer) = answers.get(name) else {
            continue;
        };
        match repository.set_who(part, answer) {
            Ok(true) => saving.saved.push(format!("Saved {name}: {answer}")),
            Ok(false) => {}
            Err(error) => {
                let why = format!("Git couldn't save it: {error}");
                saving.refused.insert(name, why);
            }
        }
    }
}

/// The settings one answer comes to, or why it can't be used.
fn read(
    name: &str,
    answer: &str,
    address: &str,
    host: Option<&CodeHost>,
) -> Result<Settings, String> {
    let mut answered = Settings::default();
    match name {
        "Reviewers" => answered.reviewers = Some(read_reviewers(answer)?),
        "Code host" => {
            let host = host_named(answer, address, host);
            let why = || format!("\"{answer}\" isn't a host Cadence knows");
            answered.host = Some(host.ok_or_else(why)?);
        }
        "Forgejo address" => {
            if !is_forge_host(answer) {
                return Err(format!("\"{answer}\" isn't a host name, or host:port"));
            }
            // the user can have gone back and picked another host since
            if let Some(CodeHost::Forgejo { repository, .. }) = host {
                answered.host = Some(CodeHost::Forgejo {
                    address: Some(answer.to_owned()),
                    repository: repository.clone(),
                });
            }
        }
        "Tests" => answered.writes_tests = Some(yes_or_no(answer)?),
        "Designs" => answered.shows_designs = Some(yes_or_no(answer)?),
        // save_who has the other two
        _ => {}
    }
    Ok(answered)
}

fn yes_or_no(answer: &str) -> Result<bool, String> {
    match answer {
        "Yes" => Ok(true),
        "No" => Ok(false),
        _ => Err(format!("\"{answer}\" isn't Yes or No")),
    }
}

/// The host with this label, with what the repository's address says about it.
/// The address of a Forgejo that's known already stays.
fn host_named(label: &str, address: &str, known: Option<&CodeHost>) -> Option<CodeHost> {
    let repository = project::origin(address)
        .slug
        .filter(|slug| is_forge_slug(slug));
    match label {
        "GitHub" => Some(CodeHost::GitHub { repository }),
        "GitLab" => Some(CodeHost::GitLab { repository }),
        "Forgejo" => {
            let known = match known {
                Some(CodeHost::Forgejo { address, .. }) => address.clone(),
                _ => None,
            };
            Some(CodeHost::Forgejo {
                address: web_address(address).or(known),
                repository,
            })
        }
        "None" => Some(CodeHost::NoHost),
        _ => None,
    }
}

/// The address to browse to, when git uses the same one.
fn web_address(address: &str) -> Option<String> {
    let start = address.get(..6)?;
    let origin = project::origin(address);
    let (host, port) = (origin.host?, origin.port?);
    let web = if port == "443" {
        host
    } else {
        format!("{host}:{port}")
    };
    (start.eq_ignore_ascii_case("https:") && is_forge_host(&web)).then_some(web)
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
    let is_named = |label: &&str| {
        let host = host.as_ref();
        host.is_some_and(|host| host.contains(&label.to_lowercase()))
    };
    let named = HOSTS.into_iter().find(is_named).unwrap_or("None");
    let is_none = named == "None";
    let mut listed = vec![named];
    listed.extend(HOSTS.into_iter().filter(|label| *label != named));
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
    who.missing.iter().map(|&part| {
        let what = part.name();
        let ask = format!("What {what} should your commits in this project carry?");
        Question {
            reasons: Some(format!("Git can't say who commits here: `{}`", who.problem)),
            required: true,
            ..Question::new(who_question(part), ask)
        }
    })
}

/// A setup question that takes Yes or No, with Yes the one recommended.
fn yes_or_no_question(name: &str, ask: &str, reasons: &str, downside: &str) -> Question {
    Question {
        choices: choices(&["Yes", "No"]),
        reasons: Some(reasons.into()),
        downside: Some(downside.into()),
        ..Question::new(name, ask)
    }
}

fn tests_question() -> Question {
    yes_or_no_question(
        "Tests",
        "Should Cadence write tests?",
        "Yes means one test for each acceptance criterion and one for each bug that reached a user. They tell you when a later change breaks something.",
        "Writing and running them takes time and tokens.",
    )
}

fn designs_question() -> Question {
    yes_or_no_question(
        "Designs",
        "Do you want to see the design before anything is built?",
        "You see which classes are new or change and how they work together, while it's still easy to change them.",
        "An item with a design waits for your yes before its tasks are written.",
    )
}

/// The setup questions still open, and what's missing.
fn open(
    here: &Here,
    settings: &Settings,
    answers: &Answers,
    refused: &Refused,
    address: &str,
    who: Option<Who>,
) -> Setup {
    // from the first answer to the command's own questions on, the rest waits for the next run
    let is_begun = answers
        .keys()
        .any(|name| !SETUP_NAMES.contains(&name.as_str()));
    let can_ask = |name: &str, is_open: bool| refused.contains_key(name) || (is_open && !is_begun);
    let is_host_open = settings.host.is_none() && project::origin(address).forge().is_none();
    let is_address_open = matches!(settings.host, Some(CodeHost::Forgejo { address: None, .. }));
    let mut lookups = Vec::new();
    if can_ask("Reviewers", settings.reviewers.is_none()) && !here.is_line {
        lookups = (here.outside.reviewers)("detect-models");
    }
    let (reviewers, mut missing) = reviewers_from(&lookups);
    let mut questions: Vec<Question> = reviewers.into_iter().collect();
    if can_ask("Code host", is_host_open) {
        questions.push(host_question(address));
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
    if can_ask("Tests", settings.writes_tests.is_none()) {
        questions.push(tests_question());
    }
    if can_ask("Designs", settings.shows_designs.is_none()) {
        questions.push(designs_question());
    }
    let questions = questions
        .into_iter()
        .map(|question| match refused.get(question.name.as_str()) {
            Some(why) => question.asked_again(why),
            None => question,
        })
        .collect();
    missing.extend(key_file(here.outside.settings).err());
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
