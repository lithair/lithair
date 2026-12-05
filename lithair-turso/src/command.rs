//! Trusted application commands: read, decide and atomically write several
//! declared collections of one namespace in one SQL transaction.
//!
//! No HTTP route, session or permission list is involved: authenticate before
//! calling, then check current policy inside the decision **before** looking up
//! a receipt. Decisions must be deterministic and free of external effects;
//! rollback cannot undo network, file or process changes. See the README.
use crate::{
    execute_cached, query_cached, Database, Error, Result, SqlModel, MAX_BATCH_SIZE,
    MAX_DOCUMENT_BYTES,
};
use serde_json::Value as Json;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    panic::{catch_unwind, AssertUnwindSafe},
    pin::Pin,
    sync::Arc,
    task::Poll,
};
use tokio::sync::Mutex as AsyncMutex;
use turso::{params, Connection, Statement};

/// The future a decision returns; it borrows the transaction view.
pub type Decided<'a> = Pin<Box<dyn Future<Output = anyhow::Result<Decision>> + Send + 'a>>;

/// The future a read-only snapshot returns; it borrows the transaction view.
pub type ReadFuture<'a, T> = Pin<Box<dyn Future<Output = anyhow::Result<T>> + Send + 'a>>;

/// A record change. The whole batch commits or none of it does.
pub enum Write {
    Put { collection: String, key: String, value: Json, schema: Option<(u32, &'static str)> },
    Delete { collection: String, key: String },
}
impl Write {
    /// Put a JSON object into an application-owned (untracked) collection.
    pub fn put(collection: impl Into<String>, key: impl Into<String>, value: Json) -> Self {
        Self::Put { collection: collection.into(), key: key.into(), value, schema: None }
    }
    pub fn delete(collection: impl Into<String>, key: impl Into<String>) -> Self {
        Self::Delete { collection: collection.into(), key: key.into() }
    }
    /// Put a typed model into its prepared partition. Runs `validate`, not the
    /// permission hooks: the decision is trusted and enforces its own policy.
    /// The commit is refused unless the partition has exactly this model's schema.
    pub fn model<T: SqlModel>(value: &T) -> Result<Self> {
        value.validate().map_err(Error::Validation)?;
        Ok(Self::Put {
            collection: T::COLLECTION.into(),
            key: value.get_primary_key(),
            value: serde_json::to_value(value)?,
            schema: Some((T::VERSION, T::SCHEMA)),
        })
    }
    fn target(&self) -> (&str, &str) {
        match self {
            Self::Put { collection, key, .. } | Self::Delete { collection, key } => {
                (collection, key)
            }
        }
    }
}

/// `Read` returns without writing (for example an authorized receipt replay).
/// `Commit` writes every record atomically, then returns the reply.
pub enum Decision {
    Read(Json),
    Commit { writes: Vec<Write>, reply: Json },
}

const GET_DOCUMENT_SQL: &str =
    "SELECT body FROM lithair_documents_v1 WHERE namespace = ?1 AND model = ?2 AND id = ?3";

/// Committed state inside a command or read-only transaction.
pub struct View<'a> {
    connection: &'a Connection,
    commands: &'a Commands,
    /// Prepared point-read statement reused across `get` and `get_many` calls
    /// within the same transaction without re-entering the connection's
    /// statement cache or cloning the compiled VDBE program on each lookup.
    get_stmt: AsyncMutex<Option<Statement>>,
}
impl<'a> View<'a> {
    fn new(connection: &'a Connection, commands: &'a Commands) -> Self {
        Self { connection, commands, get_stmt: AsyncMutex::new(None) }
    }

    pub async fn get(&self, collection: &str, key: &str) -> Result<Option<Json>> {
        self.commands.declared(collection)?;
        let mut guard = self.get_stmt.lock().await;
        if guard.is_none() {
            *guard = Some(self.connection.prepare_cached(GET_DOCUMENT_SQL).await?);
        }
        let stmt = guard.as_mut().expect("prepared above");
        stmt.reset()?;
        let mut rows =
            stmt.query(params![self.commands.namespace.as_str(), collection, key]).await?;
        let result = match rows.next().await? {
            Some(row) => Ok(Some(serde_json::from_str(&row.get::<String>(0)?)?)),
            None => Ok(None),
        };
        drop(rows);
        result
    }

    /// Read multiple known keys of one declared collection by reusing a single
    /// prepared primary-key lookup statement across deduplicated keys. Keys
    /// absent from the collection are omitted from the returned map.
    pub async fn get_many<K: AsRef<str>>(
        &self,
        collection: &str,
        keys: &[K],
    ) -> Result<BTreeMap<String, Json>> {
        self.commands.declared(collection)?;
        let unique: BTreeSet<&str> = keys.iter().map(AsRef::as_ref).collect();
        let mut found = BTreeMap::new();
        if unique.is_empty() {
            return Ok(found);
        }
        let mut guard = self.get_stmt.lock().await;
        if guard.is_none() {
            *guard = Some(self.connection.prepare_cached(GET_DOCUMENT_SQL).await?);
        }
        let stmt = guard.as_mut().expect("prepared above");
        let namespace = self.commands.namespace.as_str();
        for key in unique {
            stmt.reset()?;
            let mut rows = stmt.query(params![namespace, collection, key]).await?;
            if let Some(row) = rows.next().await? {
                found.insert(key.to_owned(), serde_json::from_str(&row.get::<String>(0)?)?);
            }
            drop(rows);
        }
        Ok(found)
    }

    /// Read a typed record; refused unless the partition has this model's schema.
    pub async fn model<T: SqlModel>(&self, id: &str) -> Result<Option<T>> {
        schema_matches(
            self.connection,
            &self.commands.namespace,
            T::COLLECTION,
            T::VERSION,
            T::SCHEMA,
        )
        .await?;
        match self.get(T::COLLECTION, id).await? {
            Some(value) => Ok(Some(serde_json::from_value(value)?)),
            None => Ok(None),
        }
    }
    /// Up to `limit` (1..=MAX_PAGE_SIZE) records after `after`, in key order.
    pub async fn list(
        &self,
        collection: &str,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<(String, Json)>> {
        self.commands.declared(collection)?;
        if limit == 0 || limit > crate::MAX_PAGE_SIZE {
            return Err(Error::InvalidInput(format!(
                "page limit must be 1..{}",
                crate::MAX_PAGE_SIZE
            )));
        }
        let mut rows = query_cached(
            self.connection,
            "SELECT id, body FROM lithair_documents_v1 WHERE namespace = ?1 AND model = ?2 AND (?3 IS NULL OR id > ?3) ORDER BY id LIMIT ?4",
            params![self.commands.namespace.as_str(), collection, after, i64::from(limit)],
        )
        .await?;
        let mut page = Vec::new();
        while let Some(row) = rows.next().await? {
            page.push((row.get::<String>(0)?, serde_json::from_str(&row.get::<String>(1)?)?));
        }
        Ok(page)
    }
}

/// Application commands over declared collections of one trusted namespace.
#[derive(Clone)]
pub struct Commands {
    database: Database,
    namespace: String,
    collections: Arc<BTreeSet<String>>,
}

impl Database {
    /// Namespace and collections are chosen by trusted code, never by a client.
    pub fn commands(&self, namespace: &str, collections: &[&str]) -> Result<Commands> {
        let declared: BTreeSet<String> = collections.iter().map(|c| (*c).to_owned()).collect();
        if namespace.is_empty()
            || namespace.len() > 128
            || declared.is_empty()
            || declared.len() != collections.len()
            || declared.iter().any(|c| c.is_empty() || c.len() > 128)
        {
            return Err(Error::InvalidInput(
                "declare 1..128-byte namespace and distinct 1..128-byte collections".into(),
            ));
        }
        Ok(Commands {
            database: self.clone(),
            namespace: namespace.into(),
            collections: Arc::new(declared),
        })
    }
}

impl Commands {
    /// Run a read-only snapshot over committed state without acquiring the
    /// shared write connection or a `BEGIN IMMEDIATE` write lock.
    ///
    /// Multiple `read` calls execute concurrently on pooled `query_only`
    /// connections under `BEGIN DEFERRED`, each observing a consistent snapshot
    /// of committed writes. Use [`Self::execute`] whenever a decision may commit
    /// writes or needs serializability against concurrent writers.
    pub async fn read<T, F>(&self, inspect: F) -> Result<T>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(&'a View<'a>) -> ReadFuture<'a, T> + Send + 'static,
    {
        let mut reader = self.database.acquire_reader().await?;
        let transaction = reader
            .connection_mut()
            .transaction_with_behavior(turso::transaction::TransactionBehavior::Deferred)
            .await?;
        let result = self.run_read(&transaction, inspect).await;
        // Release the WAL read mark explicitly; propagate any rollback error.
        transaction.rollback().await?;
        reader.mark_reusable();
        result
    }

    async fn run_read<T, F>(&self, connection: &Connection, inspect: F) -> Result<T>
    where
        F: for<'a> FnOnce(&'a View<'a>) -> ReadFuture<'a, T>,
    {
        let view = View::new(connection, self);
        let panicked = || Error::Command(anyhow::anyhow!("read decision panicked"));
        let mut future =
            catch_unwind(AssertUnwindSafe(|| inspect(&view))).map_err(|_| panicked())?;
        let result = std::future::poll_fn(|cx| {
            match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(cx))) {
                Ok(Poll::Pending) => Poll::Pending,
                Ok(Poll::Ready(result)) => Poll::Ready(result.map_err(Error::Command)),
                Err(_) => Poll::Ready(Err(panicked())),
            }
        })
        .await;
        drop(future);
        result
    }

    /// Run `decide` and commit its writes in one `BEGIN IMMEDIATE` transaction.
    /// Returns only after commit. An error or panic in the decision, or any
    /// invalid write, rolls back everything.
    ///
    /// The decision holds the shared connection: keep it short, never block or
    /// perform I/O outside `View`. Once admitted, the command completes even if
    /// the caller drops this future, so a timeout or lost response is an
    /// unknown outcome: retry with the same business key, which the decision
    /// resolves through its own durable receipt.
    pub async fn execute<F>(&self, decide: F) -> Result<Json>
    where
        F: for<'a> FnOnce(&'a View<'a>) -> Decided<'a> + Send + 'static,
    {
        let commands = self.clone();
        tokio::spawn(async move {
            let mut touched = Vec::new();
            let result = async {
                let mut connection = commands.database.connection.lock().await;
                let transaction = connection
                    .transaction_with_behavior(turso::transaction::TransactionBehavior::Immediate)
                    .await?;
                match commands.run(&transaction, decide, &mut touched).await {
                    Ok(reply) => {
                        transaction.commit().await?;
                        Ok(reply)
                    }
                    Err(error) => {
                        // A rollback error must remain visible to the caller.
                        transaction.rollback().await?;
                        Err(error)
                    }
                }
            }
            .await;
            // After the transaction ends, whatever its outcome (RFC 304).
            for (collection, key) in &touched {
                commands.database.invalidate(&commands.namespace, collection, key);
            }
            result
        })
        .await?
    }

    /// `touched` receives every record the decision writes, for invalidation.
    async fn run<F>(
        &self,
        connection: &Connection,
        decide: F,
        touched: &mut Vec<(String, String)>,
    ) -> Result<Json>
    where
        F: for<'a> FnOnce(&'a View<'a>) -> Decided<'a>,
    {
        let view = View::new(connection, self);
        // Catch panics while the transaction is still in scope, so rollback is
        // explicit rather than deferred to the connection's next use.
        let panicked = || Error::Command(anyhow::anyhow!("command decision panicked"));
        let mut decided =
            catch_unwind(AssertUnwindSafe(|| decide(&view))).map_err(|_| panicked())?;
        let decision = std::future::poll_fn(|cx| {
            match catch_unwind(AssertUnwindSafe(|| decided.as_mut().poll(cx))) {
                Ok(Poll::Pending) => Poll::Pending,
                Ok(Poll::Ready(result)) => Poll::Ready(result.map_err(Error::Command)),
                Err(_) => Poll::Ready(Err(panicked())),
            }
        })
        .await?;
        drop(decided);
        let (writes, reply) = match decision {
            Decision::Read(reply) => return Ok(reply),
            Decision::Commit { writes, reply } => (writes, reply),
        };
        let mut encoded = Vec::with_capacity(writes.len());
        self.check(&writes, &mut encoded)?;
        touched.extend(writes.iter().map(|w| {
            let (collection, key) = w.target();
            (collection.to_owned(), key.to_owned())
        }));
        for (write, body) in writes.iter().zip(encoded) {
            let (collection, key) = write.target();
            match write {
                Write::Put { schema, .. } => {
                    let tracked = stored_schema(connection, &self.namespace, collection).await?;
                    match (schema, tracked) {
                        (Some((version, schema)), Some((v, s)))
                            if v == *version && s == *schema => {}
                        (Some(_), _) => {
                            return Err(Error::Schema(format!(
                                "{}/{collection} is not prepared with this model's schema",
                                self.namespace
                            )))
                        }
                        (None, Some(_)) => {
                            return Err(Error::InvalidInput(format!(
                                "{collection} is a typed model partition; use Write::model"
                            )))
                        }
                        (None, None) => {}
                    }
                    execute_cached(
                        connection,
                        "INSERT INTO lithair_documents_v1 (namespace, model, id, body) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (namespace, model, id) DO UPDATE SET body = excluded.body",
                        params![self.namespace.as_str(), collection, key, body],
                    )
                    .await?;
                }
                Write::Delete { .. } => {
                    execute_cached(
                        connection,
                        "DELETE FROM lithair_documents_v1 WHERE namespace = ?1 AND model = ?2 AND id = ?3",
                        params![self.namespace.as_str(), collection, key],
                    )
                    .await?;
                }
            }
        }
        Ok(reply)
    }

    /// Validate the whole batch before the first statement runs.
    fn check(&self, writes: &[Write], encoded: &mut Vec<String>) -> Result<()> {
        if writes.is_empty() || writes.len() > MAX_BATCH_SIZE {
            return Err(Error::InvalidInput(format!("batch size must be 1..{MAX_BATCH_SIZE}")));
        }
        let mut seen = BTreeSet::new();
        for write in writes {
            let (collection, key) = write.target();
            self.declared(collection)?;
            if key.is_empty() || key.len() > 512 || !seen.insert((collection, key)) {
                return Err(Error::InvalidInput(
                    "keys must contain 1..512 bytes and appear once per collection".into(),
                ));
            }
            encoded.push(match write {
                Write::Put { value, .. } => {
                    if !value.is_object() {
                        return Err(Error::InvalidInput("records must be JSON objects".into()));
                    }
                    let body = serde_json::to_string(value)?;
                    if body.len() > MAX_DOCUMENT_BYTES {
                        return Err(Error::InvalidInput("document exceeds 1 MiB".into()));
                    }
                    body
                }
                Write::Delete { .. } => String::new(),
            });
        }
        Ok(())
    }

    fn declared(&self, collection: &str) -> Result<()> {
        if self.collections.contains(collection) {
            Ok(())
        } else {
            Err(Error::InvalidInput(format!("undeclared collection: {collection}")))
        }
    }
}

async fn stored_schema(
    connection: &Connection,
    namespace: &str,
    collection: &str,
) -> Result<Option<(u32, String)>> {
    let mut rows = query_cached(
        connection,
        "SELECT version, schema FROM lithair_schemas_v1 WHERE namespace = ?1 AND model = ?2",
        params![namespace, collection],
    )
    .await?;
    match rows.next().await? {
        Some(row) => Ok(Some((u32::try_from(row.get::<i64>(0)?).unwrap_or(0), row.get(1)?))),
        None => Ok(None),
    }
}

async fn schema_matches(
    connection: &Connection,
    namespace: &str,
    collection: &str,
    version: u32,
    schema: &str,
) -> Result<()> {
    match stored_schema(connection, namespace, collection).await? {
        Some((v, s)) if v == version && s == schema => Ok(()),
        _ => Err(Error::Schema(format!(
            "{namespace}/{collection} is not prepared with this model's schema"
        ))),
    }
}
