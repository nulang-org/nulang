//! Database connection behind [`LibsqlStore`](super::LibsqlStore).
//!
//! Local files are opened with `rusqlite`; remote Turso databases go through
//! the `libsql` client. `libsql`'s own local engine is not used because it
//! bundles SQLite 3.47.0, which is affected by RUSTSEC-2026-0459 and cannot be
//! linked next to the patched SQLite that `rusqlite` bundles.
//!
//! The methods are `async` only because remote calls are. Local calls run to
//! completion before the first `await` returns.

use std::collections::VecDeque;

use libsql::params::{IntoParams, Params};
use libsql::{TransactionBehavior, Value};
use rusqlite::OpenFlags;

type Result<T> = std::result::Result<T, String>;

pub(super) enum Connection {
    Local(rusqlite::Connection),
    Remote(libsql::Connection),
}

impl Connection {
    /// Open or create a local database file, or `":memory:"`.
    pub(super) fn open_local(path: &str) -> Result<Self> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE;
        let conn = rusqlite::Connection::open_with_flags(path, flags).map_err(text)?;
        // rusqlite installs a 5 second busy timeout. Report contention at once
        // instead, so a locked database cannot stall an actor.
        conn.busy_timeout(std::time::Duration::ZERO).map_err(text)?;
        Ok(Self::Local(conn))
    }

    pub(super) async fn execute(&self, sql: &str, params: impl IntoParams) -> Result<u64> {
        match self {
            Self::Local(conn) => local_execute(conn, sql, params),
            Self::Remote(conn) => conn.execute(sql, params).await.map_err(text),
        }
    }

    pub(super) async fn query(&self, sql: &str, params: impl IntoParams) -> Result<Rows> {
        match self {
            Self::Local(conn) => local_query(conn, sql, params),
            Self::Remote(conn) => conn
                .query(sql, params)
                .await
                .map(Rows::Remote)
                .map_err(text),
        }
    }

    /// Visit rows one at a time until `visit` returns `false`, without
    /// buffering the rows that follow.
    pub(super) async fn query_until(
        &self,
        sql: &str,
        params: impl IntoParams,
        mut visit: impl FnMut(Row) -> bool,
    ) -> Result<()> {
        match self {
            Self::Local(conn) => {
                let mut stmt = local_prepare(conn, sql, params)?;
                let width = stmt.column_count();
                let mut rows = stmt.raw_query();
                while let Some(row) = rows.next().map_err(text)? {
                    if !visit(Row::from_local(row, width)?) {
                        break;
                    }
                }
            }
            Self::Remote(_) => {
                let mut rows = self.query(sql, params).await?;
                while let Some(row) = rows.next().await? {
                    if !visit(row) {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    /// Begin a transaction. Dropping it without committing rolls it back.
    pub(super) async fn transaction_with_behavior(
        &self,
        behavior: TransactionBehavior,
    ) -> Result<Transaction<'_>> {
        match self {
            Self::Local(conn) => {
                let behavior = match behavior {
                    TransactionBehavior::Deferred => rusqlite::TransactionBehavior::Deferred,
                    TransactionBehavior::Immediate => rusqlite::TransactionBehavior::Immediate,
                    TransactionBehavior::Exclusive => rusqlite::TransactionBehavior::Exclusive,
                    TransactionBehavior::ReadOnly => {
                        return Err("local SQLite has no read-only transactions".to_string())
                    }
                };
                rusqlite::Transaction::new_unchecked(conn, behavior)
                    .map(Transaction::Local)
                    .map_err(text)
            }
            Self::Remote(conn) => conn
                .transaction_with_behavior(behavior)
                .await
                .map(Transaction::Remote)
                .map_err(text),
        }
    }
}

pub(super) enum Transaction<'conn> {
    Local(rusqlite::Transaction<'conn>),
    Remote(libsql::Transaction),
}

impl Transaction<'_> {
    pub(super) async fn execute(&self, sql: &str, params: impl IntoParams) -> Result<u64> {
        match self {
            Self::Local(tx) => local_execute(tx, sql, params),
            Self::Remote(tx) => tx.execute(sql, params).await.map_err(text),
        }
    }

    pub(super) async fn query(&self, sql: &str, params: impl IntoParams) -> Result<Rows> {
        match self {
            Self::Local(tx) => local_query(tx, sql, params),
            Self::Remote(tx) => tx.query(sql, params).await.map(Rows::Remote).map_err(text),
        }
    }

    pub(super) async fn commit(self) -> Result<()> {
        match self {
            Self::Local(tx) => tx.commit().map_err(text),
            Self::Remote(tx) => tx.commit().await.map_err(text),
        }
    }

    pub(super) async fn rollback(self) -> Result<()> {
        match self {
            Self::Local(tx) => tx.rollback().map_err(text),
            Self::Remote(tx) => tx.rollback().await.map_err(text),
        }
    }
}

pub(super) enum Rows {
    /// Rows read so far, ending with the error that stopped the read, if any.
    Local(VecDeque<Result<Row>>),
    Remote(libsql::Rows),
}

impl Rows {
    pub(super) async fn next(&mut self) -> Result<Option<Row>> {
        match self {
            Self::Local(rows) => rows.pop_front().transpose(),
            Self::Remote(rows) => {
                let Some(row) = rows.next().await.map_err(text)? else {
                    return Ok(None);
                };
                (0..row.column_count())
                    .map(|index| row.get_value(index).map_err(text))
                    .collect::<Result<_>>()
                    .map(|cells| Some(Row { cells }))
            }
        }
    }
}

pub(super) struct Row {
    cells: Vec<Value>,
}

impl Row {
    fn from_local(row: &rusqlite::Row<'_>, width: usize) -> Result<Self> {
        use rusqlite::types::Value as Local;
        let cell = |index| {
            Ok(match row.get(index).map_err(text)? {
                Local::Null => Value::Null,
                Local::Integer(value) => Value::Integer(value),
                Local::Real(value) => Value::Real(value),
                Local::Text(value) => Value::Text(value),
                Local::Blob(value) => Value::Blob(value),
            })
        };
        let cells = (0..width).map(cell).collect::<Result<_>>()?;
        Ok(Self { cells })
    }

    pub(super) fn column_count(&self) -> usize {
        self.cells.len()
    }

    pub(super) fn get_value(&self, index: usize) -> Result<Value> {
        self.cells
            .get(index)
            .cloned()
            .ok_or_else(|| format!("no column at index {index}"))
    }

    pub(super) fn get<T: FromCell>(&self, index: usize) -> Result<T> {
        T::from_cell(self.get_value(index)?)
    }
}

pub(super) trait FromCell: Sized {
    fn from_cell(value: Value) -> Result<Self>;
}

impl FromCell for i64 {
    fn from_cell(value: Value) -> Result<Self> {
        match value {
            Value::Integer(value) => Ok(value),
            _ => Err("expected an INTEGER column".to_string()),
        }
    }
}

impl FromCell for String {
    fn from_cell(value: Value) -> Result<Self> {
        match value {
            Value::Text(value) => Ok(value),
            _ => Err("expected a TEXT column".to_string()),
        }
    }
}

impl<T: FromCell> FromCell for Option<T> {
    fn from_cell(value: Value) -> Result<Self> {
        match value {
            Value::Null => Ok(None),
            value => T::from_cell(value).map(Some),
        }
    }
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn local_prepare<'conn>(
    conn: &'conn rusqlite::Connection,
    sql: &str,
    params: impl IntoParams,
) -> Result<rusqlite::Statement<'conn>> {
    use rusqlite::types::Value as Local;
    let values = match params.into_params().map_err(text)? {
        Params::None => Vec::new(),
        Params::Positional(values) => values,
        Params::Named(_) => return Err("named SQL parameters are not supported".to_string()),
    };
    let mut stmt = conn.prepare(sql).map_err(text)?;
    // Missing parameters stay NULL and surplus ones are ignored, which is what
    // `DB.query` callers already get from libsql.
    let count = stmt.parameter_count();
    for (index, value) in values.into_iter().take(count).enumerate() {
        let value = match value {
            Value::Null => Local::Null,
            Value::Integer(value) => Local::Integer(value),
            Value::Real(value) => Local::Real(value),
            Value::Text(value) => Local::Text(value),
            Value::Blob(value) => Local::Blob(value),
        };
        stmt.raw_bind_parameter(index + 1, value).map_err(text)?;
    }
    Ok(stmt)
}

fn local_execute(conn: &rusqlite::Connection, sql: &str, params: impl IntoParams) -> Result<u64> {
    local_prepare(conn, sql, params)?
        .raw_execute()
        .map(|changed| changed as u64)
        .map_err(text)
}

fn local_query(conn: &rusqlite::Connection, sql: &str, params: impl IntoParams) -> Result<Rows> {
    let mut stmt = local_prepare(conn, sql, params)?;
    let width = stmt.column_count();
    let mut rows = stmt.raw_query();
    let mut buffered = VecDeque::new();
    loop {
        match rows.next() {
            Ok(Some(row)) => buffered.push_back(Row::from_local(row, width)),
            Ok(None) => break,
            Err(error) => {
                buffered.push_back(Err(text(error)));
                break;
            }
        }
    }
    Ok(Rows::Local(buffered))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }

    const THREE_ROWS: &str = "SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3";

    #[test]
    fn test_bundled_sqlite_has_wal_disclosure_fix() {
        // RUSTSEC-2026-0459 is fixed in SQLite 3.54.0. Ask the engine that is
        // actually linked, not the crate version.
        assert!(
            rusqlite::version_number() >= 3_054_000,
            "linked SQLite is {}",
            rusqlite::version()
        );
    }

    #[test]
    fn test_local_binding_is_lenient_about_parameter_count() {
        run(async {
            let conn = Connection::open_local(":memory:").unwrap();
            let mut rows = conn
                .query("SELECT ?1, ?2", libsql::params!["only"])
                .await
                .unwrap();
            let row = rows.next().await.unwrap().unwrap();
            assert_eq!(row.get::<String>(0).unwrap(), "only");
            assert_eq!(row.get::<Option<String>>(1).unwrap(), None);
            assert!(conn.query("SELECT 1", libsql::params!["x"]).await.is_ok());
        });
    }

    #[test]
    fn test_local_query_keeps_rows_read_before_an_error() {
        run(async {
            let conn = Connection::open_local(":memory:").unwrap();
            // abs() of the smallest integer overflows at the second row.
            let sql = "SELECT abs(column1) FROM (VALUES (1), (-9223372036854775808))";
            let mut rows = conn.query(sql, ()).await.unwrap();
            let first = rows.next().await.unwrap().unwrap();
            assert_eq!(first.get::<i64>(0).unwrap(), 1);
            assert!(rows.next().await.is_err());
            assert!(rows.next().await.unwrap().is_none());
        });
    }

    #[test]
    fn test_query_until_stops_early() {
        run(async {
            let conn = Connection::open_local(":memory:").unwrap();
            let mut seen = Vec::new();
            conn.query_until(THREE_ROWS, (), |row| {
                seen.push(row.get::<i64>(0).unwrap());
                seen.len() < 2
            })
            .await
            .unwrap();
            assert_eq!(seen, [1, 2]);
        });
    }

    #[test]
    fn test_wrong_column_type_is_an_error_not_a_panic() {
        run(async {
            let conn = Connection::open_local(":memory:").unwrap();
            let mut rows = conn.query("SELECT 'text', 1", ()).await.unwrap();
            let row = rows.next().await.unwrap().unwrap();
            assert!(row.get::<i64>(0).is_err());
            assert!(row.get::<String>(1).is_err());
            assert!(row.get::<i64>(2).is_err());
        });
    }

    #[test]
    fn test_dropped_local_transaction_rolls_back() {
        run(async {
            let conn = Connection::open_local(":memory:").unwrap();
            conn.execute("CREATE TABLE t (v INTEGER)", ())
                .await
                .unwrap();
            for commit in [false, true] {
                let tx = conn
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .await
                    .unwrap();
                tx.execute("INSERT INTO t VALUES (?1)", libsql::params![7])
                    .await
                    .unwrap();
                if commit {
                    tx.commit().await.unwrap();
                } else {
                    drop(tx);
                }
                let mut rows = conn.query("SELECT count(*) FROM t", ()).await.unwrap();
                let count: i64 = rows.next().await.unwrap().unwrap().get(0).unwrap();
                assert_eq!(count, i64::from(commit));
            }
        });
    }
}
