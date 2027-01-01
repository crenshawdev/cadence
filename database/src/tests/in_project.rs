//! Which project the guard is told a folder is in, and which settings count there.

use super::*;
use crate::{
    round::{GuardAnswer, InProject},
    settings::OnProtected,
};

#[test]
fn a_folder_is_in_the_projects_own_repository_in_one_inside_it_or_in_no_project() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    test.epic("Exports");
    let inner = inside(&project, "tests");
    let further_down = project.join("src");
    let linked = test.base.join("linked");
    let beside = test.base.join("beside");
    fs::create_dir_all(&further_down).unwrap();
    fs::create_dir_all(&beside).unwrap();
    git(
        &project,
        &["worktree", "add", "-q", linked.to_str().unwrap()],
    );

    let found = |folder: &Path| {
        test.outside(folder, |outside| {
            let here = Here::new(outside, false).unwrap();
            here.guard_answer().unwrap().project
        })
    };
    let answer = |folder: &Path, is_own_repository| {
        Some(InProject {
            folder: folder.to_string_lossy().into_owned(),
            is_own_repository,
        })
    };
    assert_eq!(found(&further_down), answer(&project, true));
    assert_eq!(found(&linked), answer(&linked, true));
    assert_eq!(found(&inner), answer(&project, false));
    assert_eq!(found(&beside), None);
}

#[test]
fn the_projects_settings_count_in_it_and_the_ones_for_all_projects_outside_one() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    test.epic("Exports");
    let inner = inside(&project, "tests");
    let beside = test.base.join("beside");
    fs::create_dir_all(&beside).unwrap();
    test.set("--global git.on_protected=refuse");
    test.set("--global git.protected_branches=main");
    test.set("git.protected_branches=main, trunk");
    test.set("git.guard_bypass=true");

    let settings = |folder: &Path| {
        let answer: GuardAnswer = test.outside(folder, |outside| {
            Here::new(outside, false).unwrap().guard_answer().unwrap()
        });
        let branches = answer.protected_branches.iter();
        let branches: Vec<String> = branches.map(BranchName::to_string).collect();
        (branches.join(" "), answer.on_protected, answer.guard_bypass)
    };
    let own = ("main trunk".to_owned(), OnProtected::Refuse, true);
    assert_eq!(settings(&project), own);
    assert_eq!(settings(&inner), own);
    let for_all = ("main".to_owned(), OnProtected::Refuse, false);
    assert_eq!(settings(&beside), for_all);
}
