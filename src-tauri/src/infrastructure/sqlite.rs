use std::path::Path;

use rusqlite::Connection;
use rusqlite_migration::{Migrations, M};

use crate::domain::{AppError, AppResult};

pub const DATABASE_FILE: &str = "aa-matome.sqlite3";

fn migrations() -> Migrations<'static> {
    Migrations::new(vec![
        M::up(include_str!("migrations/0001_initial.sql")),
        M::up(include_str!("migrations/0002_integrity.sql")),
    ])
}

pub fn configure(connection: &Connection) -> AppResult<()> {
    connection.execute_batch(
        "PRAGMA foreign_keys = ON;\n\
         PRAGMA journal_mode = WAL;\n\
         PRAGMA synchronous = NORMAL;\n\
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

pub fn open(project_root: &Path) -> AppResult<Connection> {
    let path = project_root.join(DATABASE_FILE);
    let mut connection = Connection::open(&path).map_err(|error| {
        AppError::with_details(
            "database_open_failed",
            "プロジェクトのデータベースを開けませんでした。",
            format!("{}: {error}", path.display()),
        )
    })?;
    configure(&connection)?;
    migrations().to_latest(&mut connection)?;
    Ok(connection)
}

#[cfg(test)]
pub fn open_in_memory() -> AppResult<Connection> {
    let mut connection = Connection::open_in_memory()?;
    configure(&connection)?;
    migrations().to_latest(&mut connection)?;
    Ok(connection)
}

#[cfg(test)]
mod tests {
    use super::open_in_memory;

    #[test]
    fn opens_an_in_memory_database() {
        let connection = open_in_memory().expect("SQLite in-memory connection should open");
        let value: i64 = connection
            .query_row("SELECT 1", [], |row| row.get(0))
            .expect("SQLite query should succeed");

        assert_eq!(value, 1);
    }

    #[test]
    fn applies_the_initial_schema_and_constraints() {
        let connection = open_in_memory().expect("migration should succeed");
        let tables: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('project_meta','source_indexes','source_documents','source_fetches','threads','posts','post_references','episodes','episode_ranges','episode_posts','build_runs')",
                [],
                |row| row.get(0),
            )
            .expect("schema query should succeed");
        assert_eq!(tables, 11);
    }
}
