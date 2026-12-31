//! What can go wrong with a patch: its name, saving it, and bringing it into the working branch.

use super::*;

#[test]
fn a_patch_never_has_the_name_of_an_epics_branch_even_one_thats_gone() {
    let test = Test::new();
    let (project, inner) = bugs(&test, 1);
    git(&project, &["switch", "-q", "main"]);
    git(&project, &["branch", "-q", "-D", "v7"]);
    let was = branches([&project, &inner]);

    let again = name_patch(&test, "1", "v7");
    assert_eq!(asked(&again), ["Patch branch"], "{again}");
    let reasons = question(&again, "Patch branch")["reasons"].clone();
    let reasons = reasons.as_str().unwrap();
    assert!(
        reasons.starts_with("v7 is the branch of epic 1, Exports, so pick another name."),
        "{reasons}"
    );
    assert_eq!(branches([&project, &inner]), was);
    assert_eq!(test.rows("goes_in", "backlog"), [json!([null])]);
}

#[test]
fn a_patch_branch_is_taken_away_again_when_the_answer_cant_be_saved() {
    let test = Test::new();
    let (project, inner) = bugs(&test, 1);
    behind(
        &test,
        "CREATE TRIGGER refused BEFORE UPDATE ON backlog BEGIN SELECT RAISE(ABORT, 'not today'); END",
    );
    let was = branches([&project, &inner]);

    let refused = name_patch(&test, "1", "hotfix");
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(
        refused["detail"].as_str().unwrap().contains("not today"),
        "{refused}"
    );
    assert_eq!(branches([&project, &inner]), was);
    // the same name is still free
    behind(&test, "DROP TRIGGER refused");
    let saved = name_patch(&test, "1", "hotfix");
    assert_eq!(saved["ok"], true, "{saved}");
    assert_eq!(both_on(&project, &inner), pair("hotfix", "hotfix"));
}

#[test]
fn a_patch_is_committed_even_when_the_branch_is_set_to_merge_without_a_commit() {
    let test = Test::new();
    let project = patch_to_ship(&test);
    git(
        &project,
        &["config", "branch.v7.mergeOptions", "--no-commit"],
    );
    release_line(&test, "v6.0.3");

    let yes = release_call(&test, "v6.0.3", json!({"Bring in": "Yes"}), &out("v6.0.3"));
    assert_eq!(yes["text"], "patch-6.0.3 is in v7 now.", "{yes}");
    assert_eq!(lacks(&project, "v7"), "0");
    assert!(!has_open_merge(&project));
}

#[test]
fn a_patch_main_had_already_is_brought_in_and_not_what_main_merged_after_it() {
    let test = Test::new();
    let project = patch_to_ship(&test);
    git(&project, &["switch", "-q", "main"]);
    git(&project, &["merge", "-q", "--no-ff", "patch-6.0.3"]);
    git(&project, &["switch", "-q", "-c", "unrelated"]);
    commit(&project, "other.txt", "something else");
    git(&project, &["switch", "-q", "main"]);
    git(&project, &["merge", "-q", "--no-ff", "unrelated"]);
    git(&project, &["switch", "-q", "patch-6.0.3"]);
    release_line(&test, "v6.0.3");

    let yes = release_call(&test, "v6.0.3", json!({"Bring in": "Yes"}), &out("v6.0.3"));
    assert_eq!(yes["text"], "patch-6.0.3 is in v7 now.", "{yes}");
    assert_eq!(git(&project, &["show", "v7:fix.txt"]), "fixed");
    assert_eq!(lacks(&project, "v7"), "0");
}

#[test]
fn closing_on_a_clash_leaves_out_the_branch_that_took_the_patch_in_that_call() {
    let test = Test::new();
    let project = patch_and_two_branches(&test);
    commit_on(&project, "v7", "fix.txt", "theirs");
    release_line(&test, "v6.0.3");

    let yes = release_call(&test, "v6.0.3", json!({"Bring in": "Yes"}), &out("v6.0.3"));
    assert_eq!(asked(&yes), ["Clash"], "{yes}");
    assert_eq!(yes["saved"], "patch-6.0.3 is in v8 now.");
    assert_eq!(yes["unsaved"], "patch-6.0.3 isn't in v7 yet");
}
