use turso::{
    Connection, IntoParams, Row, Rows,
    transaction::{Transaction, TransactionBehavior},
};

use crate::{Error, Result};

/// A deferred transaction entered with SQLite query-only enforcement enabled.
pub(crate) struct Deferred<'connection>(Transaction<'connection>);

impl<'connection> Deferred<'connection> {
    #[expect(
        clippy::disallowed_methods,
        reason = "this is the sole classified deferred-transaction constructor"
    )]
    pub(crate) async fn begin(connection: &'connection mut Connection) -> Result<Self> {
        set_query_only(connection, true).await?;
        connection
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .await
            .map(Self)
            .map_err(|error| Error::backend("begin deferred transaction", error))
    }

    pub(crate) async fn commit(self) -> Result<()> {
        self.0
            .commit()
            .await
            .map_err(|error| Error::backend("commit read transaction", error))
    }

    pub(crate) async fn rollback(self, operation: Error) -> Error {
        match self.0.rollback().await {
            Ok(()) => operation,
            Err(rollback) => Error::cleanup(operation, rollback),
        }
    }

    /// The sole raw-query boundary for a read transaction. Rows are mapped
    /// and drained here so no backend cursor can outlive the transaction.
    pub(crate) async fn query_map<P, T, F>(
        &self,
        sql: impl AsRef<str>,
        params: P,
        map: F,
    ) -> Result<Vec<T>>
    where
        P: IntoParams,
        F: FnMut(&Row) -> Result<T>,
    {
        query_map(&self.0, sql, params, map).await
    }
}

/// An immediate transaction entered with SQLite query-only enforcement disabled.
pub(crate) struct Immediate<'connection>(Transaction<'connection>);

impl<'connection> Immediate<'connection> {
    #[expect(
        clippy::disallowed_methods,
        reason = "this is the sole classified immediate-transaction constructor"
    )]
    pub(crate) async fn begin(connection: &'connection mut Connection) -> Result<Self> {
        set_query_only(connection, false).await?;
        connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await
            .map(Self)
            .map_err(|error| Error::backend("begin immediate transaction", error))
    }

    pub(crate) async fn commit(self) -> Result<()> {
        self.0.commit().await.map_err(Error::commit_unknown)
    }

    pub(crate) async fn rollback(self, operation: Error) -> Error {
        match self.0.rollback().await {
            Ok(()) => operation,
            Err(rollback) => Error::cleanup(operation, rollback),
        }
    }

    /// The sole raw-query boundary for a write transaction. Rows are mapped
    /// and drained here so no backend cursor can outlive the transaction.
    pub(crate) async fn query_map<P, T, F>(
        &self,
        sql: impl AsRef<str>,
        params: P,
        map: F,
    ) -> Result<Vec<T>>
    where
        P: IntoParams,
        F: FnMut(&Row) -> Result<T>,
    {
        query_map(&self.0, sql, params, map).await
    }

    /// The sole explicit mutation boundary; deferred operations are also
    /// protected by the connection-local query-only guard.
    #[expect(
        clippy::disallowed_methods,
        reason = "this is the sole write-capability statement boundary"
    )]
    pub(crate) async fn execute<P>(&self, sql: impl AsRef<str>, params: P) -> Result<u64>
    where
        P: IntoParams,
    {
        self.0
            .execute(sql, params)
            .await
            .map_err(|error| Error::backend("execute write statement", error))
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "this is the sole write-capability batch boundary"
    )]
    pub(crate) async fn execute_batch(&self, sql: impl AsRef<str>) -> Result<()> {
        self.0
            .execute_batch(sql)
            .await
            .map_err(|error| Error::backend("execute write batch", error))
    }

    pub(crate) fn last_insert_rowid(&self) -> i64 {
        self.0.last_insert_rowid()
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "this is the sole backend-enforced read/write capability switch"
)]
async fn set_query_only(connection: &Connection, enabled: bool) -> Result<()> {
    let value = i64::from(enabled);
    connection
        .execute(format!("PRAGMA query_only = {value}"), ())
        .await
        .map_err(|error| Error::backend("configure query-only enforcement", error))?;
    let mut rows = connection
        .query("PRAGMA query_only", ())
        .await
        .map_err(|error| Error::backend("read query-only enforcement", error))?;
    let row = rows
        .next()
        .await
        .map_err(|error| Error::backend("read query-only enforcement row", error))?
        .ok_or_else(|| Error::invalid_schema("query_only", "pragma returned no row"))?;
    let observed = row
        .get::<i64>(0)
        .map_err(|error| Error::backend("decode query-only enforcement", error))?;
    if rows
        .next()
        .await
        .map_err(|error| Error::backend("read trailing query-only row", error))?
        .is_some()
    {
        return Err(Error::invalid_schema(
            "query_only",
            "pragma returned more than one row",
        ));
    }
    if observed != value {
        return Err(Error::invalid_schema(
            "query_only",
            format!("expected {value}, observed {observed}"),
        ));
    }
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "this is the sole cursor-draining query boundary for both capabilities"
)]
async fn query_map<P, T, F>(
    connection: &Connection,
    sql: impl AsRef<str>,
    params: P,
    mut map: F,
) -> Result<Vec<T>>
where
    P: IntoParams,
    F: FnMut(&Row) -> Result<T>,
{
    let mut rows = connection
        .query(sql, params)
        .await
        .map_err(|error| Error::backend("execute query", error))?;
    drain_rows(&mut rows, &mut map).await
}

async fn drain_rows<T, F>(rows: &mut Rows, map: &mut F) -> Result<Vec<T>>
where
    F: FnMut(&Row) -> Result<T>,
{
    let mut values = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|error| Error::backend("advance query rows", error))?
    {
        values.push(map(&row)?);
    }
    Ok(values)
}
