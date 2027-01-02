//! What an item changed, and who gets to see it.

use std::collections::BTreeSet;

use super::{Test, branch_name, commit, git, inside, on_main};
use crate::{branch::ItemBranch, building::Building};

#[test]
fn the_changes_of_an_item_are_those_of_the_repositories_it_changed_something_in() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    let docs = inside(&project, "docs");
    for folder in [&project, &docs] {
        git(folder, &["switch", "-q", "-c", "cadence/1"]);
    }
    let merges_into = [("", "main"), ("docs", "side")];
    let merges_into = merges_into.map(|(place, back)| (place.to_owned(), branch_name(back)));
    let building = Building::new(merges_into.into(), BTreeSet::new());
    let branch = ItemBranch::new(&project, branch_name("cadence/1"), Some(&building)).unwrap();
    let changed = || {
        let changes = branch.changes().unwrap().into_iter();
        let changes = changes.map(|one| (one.repository.place().to_owned(), one.diff));
        changes.collect::<Vec<_>>()
    };

    commit(&docs, "guide.md", "how\n");
    let only_docs = changed();
    let [(place, diff)] = &only_docs[..] else {
        panic!("{only_docs:?}");
    };
    assert_eq!(place, "docs");
    assert!(diff.contains("+++ b/docs/guide.md\n"), "{diff}");

    commit(&project, "export.txt", "rows\n");
    let both = changed();
    let places: Vec<&str> = both.iter().map(|(place, _)| place.as_str()).collect();
    assert_eq!(places, ["", "docs"]);

    git(&project, &["branch", "-q", "-D", "main"]);
    assert!(branch.changes().is_err());
}
