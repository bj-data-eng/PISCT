use turso::{
    Connection, IntoParams, Row, Rows,
    transaction::{Transaction, TransactionBehavior},
};

use crate::{Error, Result};

pub(crate) struct Deferred<'connection>(Transaction<'connection>);

impl<'connection> Deferred<'connection> {
    #[expect(
        clippy::disallowed_methods,
        reason = "this is the sole classified deferred-transaction constructor"
    )]
    pub(crate) async fn begin(connection: &'connection mut Connection) -> Result<Self> {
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

pub(crate) struct Immediate<'connection>(Transaction<'connection>);

impl<'connection> Immediate<'connection> {
    #[expect(
        clippy::disallowed_methods,
        reason = "this is the sole classified immediate-transaction constructor"
    )]
    pub(crate) async fn begin(connection: &'connection mut Connection) -> Result<Self> {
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

    /// The sole mutation boundary; read capabilities have no corresponding
    /// method and therefore cannot issue writes.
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

    #[allow(
        dead_code,
        reason = "the typed store insertion boundary lands in the next logical commit"
    )]
    pub(crate) fn last_insert_rowid(&self) -> i64 {
        self.0.last_insert_rowid()
    }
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
