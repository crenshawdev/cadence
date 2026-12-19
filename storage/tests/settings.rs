// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder and the settings file
// under test in it, so nothing here touches the real ~/.claude
mod common;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use common::{Home, item, item_names, refusal, says};

impl Home {
    /// The home's own settings file, where the program looks when CADENCE_GLOBAL_CONFIG isn't set.
    fn own_settings(&self) -> PathBuf {
        self.home.join(".claude").join("cadence").join("config.json")
    }

    fn write_settings(&self, file: &Path, content: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }

    /// Every file and folder under the home, as paths, for telling that a run made nothing.
    fn listing(&self) -> Vec<PathBuf> {
        fn walk(dir: &Path, into: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                into.push(path.clone());
                if path.is_dir() && !path.is_symlink() {
                    walk(&path, into);
                }
            }
        }
        let mut found = Vec::new();
        walk(&self.home, &mut found);
        found.sort();
        found
    }
}

fn names_a_database(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| entries.flatten().any(|e| e.file_name().to_string_lossy().starts_with("cadence.db")))
}

#[test]
fn the_setting_moves_the_database_to_its_folder_and_a_section_under_projects_is_never_read() {
    let h = Home::new("settings-moves");
    let named = h.folder("big drive");
    let other = h.folder("third");
    let section = json!({"database": {"folder": named}, "projects": {"anything": {"database": {"folder": other}}}});
    h.write_settings(&h.own_settings(), &section.to_string());

    h.save_in(&h.home, json!([item("kept")]));
    assert_eq!(item_names(&h.backlog_in(&h.home)), ["kept"]);
    assert!(named.join("cadence.db").is_file());
    assert!(!names_a_database(&h.home.join(".claude").join("cadence")), "the default folder got a database");
    assert!(!names_a_database(&other), "a section under projects named the folder");

    // the folder can be a link to one, as a mounted drive often is
    #[cfg(unix)]
    {
        let link = h.home.join("link");
        std::os::unix::fs::symlink(&named, &link).unwrap();
        h.write_settings(&h.own_settings(), &json!({"database": {"folder": link}}).to_string());
        assert_eq!(item_names(&h.backlog_in(&h.home)), ["kept"]);
    }
}

#[test]
fn a_named_folder_that_is_not_there_is_refused_with_nothing_made_and_is_used_once_it_exists() {
    let h = Home::new("settings-missing");
    let folder = h.home.join("unplugged").join("cadence");
    h.write_settings(&h.own_settings(), &json!({"database": {"folder": folder}}).to_string());
    let before = h.listing();
    let shown = folder.to_str().unwrap();

    let asked = |h: &Home| {
        vec![
            h.run_in(&h.home, &["save"], &json!({"records": [item("x")]}).to_string()),
            h.ask_backlog_in(&h.home),
            h.run_in(&h.home, &["project", "new"], ""),
            h.run_in(&h.home, &["project", "same", "/old/place"], ""),
        ]
    };
    for run in asked(&h) {
        let answer = refusal(run);
        assert_eq!(answer["reason"], "database-folder");
        says(&answer, "detail", &[shown, "database.folder"]);
        says(&answer, "hint", &["connect the drive", "database.folder", h.own_settings().to_str().unwrap()]);
        assert_eq!(h.listing(), before, "a refused command made something");
    }

    // a path that is a file is no folder either
    fs::create_dir_all(folder.parent().unwrap()).unwrap();
    fs::write(&folder, "not a folder").unwrap();
    for run in asked(&h) {
        let answer = refusal(run);
        assert_eq!(answer["reason"], "database-folder");
        says(&answer, "detail", &[shown, "is not a folder"]);
    }
    fs::remove_file(&folder).unwrap();

    // made by the user, the folder holds no database yet: a read finds nothing and a save makes the file
    fs::create_dir(&folder).unwrap();
    assert_eq!(h.backlog_in(&h.home)["items"], json!([]));
    assert!(!names_a_database(&folder));
    h.save_in(&h.home, json!([item("x")]));
    assert!(folder.join("cadence.db").is_file());
    assert!(!names_a_database(&h.home.join(".claude").join("cadence")));
}

#[test]
fn a_settings_file_that_cannot_be_used_is_refused_and_a_null_value_means_the_default_folder() {
    let h = Home::new("settings-bad");
    let file = h.own_settings();
    let full = h.folder("somewhere");
    let cases: Vec<(&str, String)> = vec![
        ("empty file", String::new()),
        ("not JSON", r#"{"database": "#.to_string()),
        ("an array", "[]".to_string()),
        ("a string", r#""x""#.to_string()),
        ("a null", "null".to_string()),
        ("database is text", r#"{"database": "x"}"#.to_string()),
        ("database is an array", r#"{"database": []}"#.to_string()),
        ("folder is a number", r#"{"database": {"folder": 5}}"#.to_string()),
        ("folder is a boolean", r#"{"database": {"folder": true}}"#.to_string()),
        ("folder is a list", json!({"database": {"folder": [full]}}).to_string()),
        ("folder is empty", r#"{"database": {"folder": ""}}"#.to_string()),
        ("folder is relative", r#"{"database": {"folder": "data/db"}}"#.to_string()),
        ("folder is in the home spelling", r#"{"database": {"folder": "~/x"}}"#.to_string()),
    ];
    for (what, content) in &cases {
        h.write_settings(&file, content);
        for run in [h.run_in(&h.home, &["save"], &json!({"records": [item("x")]}).to_string()), h.ask_backlog_in(&h.home)] {
            let answer = refusal(run);
            let shown = file.to_str().unwrap();
            assert_eq!(answer["reason"], "bad-settings", "{what}: {answer}");
            says(&answer, "detail", &[shown]);
        }
        assert!(!names_a_database(&h.home.join(".claude").join("cadence")), "{what}: a database was made");
    }

    // a settings file that is a folder can't be read
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    let answer = refusal(h.ask_backlog_in(&h.home));
    assert_eq!(answer["reason"], "bad-settings");
    says(&answer, "detail", &["can't be read"]);
    fs::remove_dir(&file).unwrap();

    // a link to a file that isn't there is a drive that went away, not a missing settings file
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(h.home.join("gone").join("config.json"), &file).unwrap();
        let answer = refusal(h.run_in(&h.home, &["save"], &json!({"records": [item("x")]}).to_string()));
        assert_eq!(answer["reason"], "bad-settings");
        says(&answer, "detail", &[file.to_str().unwrap(), "can't be read"]);
        assert!(!names_a_database(&h.home.join(".claude").join("cadence")));
        fs::remove_file(&file).unwrap();

        // so is a default folder that is a link to a folder that isn't there: the save and the read are both refused
        let cadence = h.home.join(".claude").join("cadence");
        fs::remove_dir_all(&cadence).unwrap();
        let gone = h.home.join("unplugged");
        std::os::unix::fs::symlink(&gone, &cadence).unwrap();
        for run in [h.run_in(&h.home, &["save"], &json!({"records": [item("x")]}).to_string()), h.ask_backlog_in(&h.home)] {
            let answer = refusal(run);
            assert_eq!(answer["reason"], "bad-settings");
            says(&answer, "detail", &[file.to_str().unwrap(), "can't be read"]);
            says(&answer, "hint", &["connect the drive"]);
        }
        assert!(!gone.exists());
        fs::remove_file(&cadence).unwrap();
    }

    // no settings file at all, no setting, and nulls: the default folder
    for (n, content) in [None, Some("{}"), Some(r#"{"database": null}"#), Some(r#"{"database": {}}"#), Some(r#"{"database": {"folder": null}}"#)].into_iter().enumerate() {
        let h = Home::new(&format!("settings-default-{n}"));
        if let Some(content) = content {
            h.write_settings(&h.own_settings(), content);
        }
        h.save_in(&h.home, json!([item("kept")]));
        assert_eq!(item_names(&h.backlog_in(&h.home)), ["kept"], "{content:?}");
        assert!(h.db().is_file(), "{content:?}");
    }
}

#[test]
fn cadence_global_config_names_the_settings_file_the_program_reads() {
    let mut h = Home::new("settings-env");
    let own = h.folder("own folder");
    let theirs = h.folder("their folder");
    h.write_settings(&h.own_settings(), &json!({"database": {"folder": own}}).to_string());
    let elsewhere = h.home.join("elsewhere").join("settings.json");
    h.write_settings(&elsewhere, &json!({"database": {"folder": theirs}}).to_string());
    h.settings = Some(elsewhere.clone());

    h.save_in(&h.home, json!([item("kept")]));
    assert!(theirs.join("cadence.db").is_file());
    assert!(!names_a_database(&own), "the home's own settings file was read");

    // the file went away with its drive: the command is refused and the default folder is not used
    fs::remove_file(&elsewhere).unwrap();
    let before = h.listing();
    for run in [h.run_in(&h.home, &["save"], &json!({"records": [item("y")]}).to_string()), h.ask_backlog_in(&h.home)] {
        let answer = refusal(run);
        assert_eq!(answer["reason"], "bad-settings");
        says(&answer, "detail", &[elsewhere.to_str().unwrap(), "can't be read"]);
        says(&answer, "hint", &["CADENCE_GLOBAL_CONFIG"]);
    }
    assert_eq!(h.listing(), before);
    assert!(!names_a_database(&own) && !names_a_database(&h.home.join(".claude").join("cadence")));

    // a path that is not a full path would be a different file in every folder
    h.settings = Some(PathBuf::from("settings.json"));
    let answer = refusal(h.run_in(&h.home, &["save"], &json!({"records": [item("y")]}).to_string()));
    assert_eq!(answer["reason"], "bad-settings");
    says(&answer, "detail", &["settings.json", "not a full path"]);
    says(&answer, "hint", &["CADENCE_GLOBAL_CONFIG"]);
    assert_eq!(h.listing(), before);
}
