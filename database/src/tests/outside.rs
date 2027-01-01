//! What the outside models are asked and what comes back.

use std::{collections::BTreeSet, path::Path};

use serde_json::Value;

use super::{Test, agent, branch_name, commit, found, git, inside, save_openai, waiting_on};
use crate::{
    building::Building,
    look::{Finding, Review, Role, Unavailable},
    outside::ToReview,
    settings::Settings,
};

/// The project's change is too big for OpenAI, and it finds one thing in the other.
fn too_big_for_one(_: &Path, _: &Settings, ask: &ToReview) -> Result<Review, Unavailable> {
    let (by, repository) = (ask.by, ask.piece.repository.clone());
    if repository.as_deref() == Some("the project") {
        return Err(Unavailable {
            by,
            repository,
            why: TOO_BIG.to_owned(),
        });
    }
    let work: Value = serde_json::from_str(&ask.piece.work).unwrap();
    let artifact = work["artifact"].as_str().unwrap();
    let file = artifact
        .lines()
        .find_map(|line| line.strip_prefix("+++ b/"));
    let finding = Finding {
        place: format!("{}:1", file.unwrap()),
        ..found("No rows.")
    };
    Ok(Review {
        by,
        findings: vec![finding],
    })
}

const TOO_BIG: &str = "payload is ~155000 estimated tokens, over review.max_prompt_tokens (120000)";

#[test]
fn a_repository_that_is_too_big_is_named_at_once_and_the_other_is_still_reviewed() {
    let mut test = Test::new();
    test.review = too_big_for_one;
    let merges_into = [("", "v7"), ("tests", "side")];
    let merges_into = merges_into.map(|(place, back)| (place.to_owned(), branch_name(back)));
    let building = Building::new(merges_into.into(), BTreeSet::new());
    waiting_on(&test, Role::Outside, building);
    let project = test.project();
    let inner = inside(&project, "tests");
    for (folder, file) in [(&project, "export.txt"), (&inner, "export.test")] {
        git(folder, &["switch", "-q", "-c", "cadence/1"]);
        commit(folder, file, "rows\n");
    }
    save_openai(&test);

    let too_big = format!("openai can't review the change in the project: {TOO_BIG}");
    assert_eq!(
        agent(&test, "outside", None)["saved"],
        format!("Saved.\n{too_big}")
    );
    let item = test.here(|here| here.look().unwrap().item("1").unwrap().unwrap());
    let building = item.building();
    let look = &building.look;
    let unavailable: Vec<String> = look.unavailable.iter().map(ToString::to_string).collect();
    assert_eq!(unavailable, [too_big]);
    let places: Vec<&str> = look.findings().map(|one| one.place.as_str()).collect();
    assert_eq!(places, ["tests/export.test:1"]);
}
