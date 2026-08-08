use rusqlite::Connection;

/// SQLite の接続が可能であることを確認するための最小接続口。
pub fn open_in_memory() -> rusqlite::Result<Connection> {
    Connection::open_in_memory()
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
}
