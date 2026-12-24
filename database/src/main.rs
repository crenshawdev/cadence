use std::{env, error::Error, fs, path::Path, process::ExitCode};

use rusqlite::{Connection, TransactionBehavior};

fn main() -> ExitCode {
    let Some(home) = env::home_dir() else {
        eprintln!("cadence-database: can't find your home folder");
        return ExitCode::FAILURE;
    };
    let folder = home.join(".claude/cadence");
    if let Err(error) = make_database(&folder) {
        eprintln!(
            "cadence-database: can't make the database in {}: {error}",
            folder.display()
        );
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn make_database(folder: &Path) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(folder)?;
    let mut database = Connection::open(folder.join("cadence.db"))?;
    // Lock before looking, so two first runs can't both make the tables.
    let transaction = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !transaction.table_exists(Some("main"), "project")? {
        transaction.execute_batch(include_str!("tables.sql"))?;
    }
    transaction.commit()?;
    Ok(())
}
