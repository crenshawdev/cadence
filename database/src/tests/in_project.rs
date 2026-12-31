//! Which project the guard is told a folder is in.

use super::*;
use crate::round::InProject;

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
            Here::new(outside, false).unwrap().in_project().unwrap()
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
