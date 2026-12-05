# lithair-turso (experimental)

Optional embedded Turso storage selected on a `DeclarativeModel`. Add the
`lithair-turso` dependency to the application, then register models as usual:

```rust,ignore
#[derive(Clone, serde::Serialize, serde::Deserialize, lithair_core::DeclarativeModel)]
#[storage(turso)]
struct Archive {
    #[db(primary_key)]
    id: String,
    #[http(validate = "non_empty")]
    title: String,
}

LithairServer::new()
    .with_model::<LiveTask>("./data/tasks", "/api/tasks") // native by default
    .with_model::<Archive>("./data/archives", "/api/archives")
    .serve().await?;
```

The derive generates `SqlModel` and the adapter factory. `with_model` creates
`./data/archives/model.db` and the CRUD routes on startup. No manual repository
implementation, database opening or HTTP handlers are needed. `with_declarative_model`
and `with_model_full` honor the same selection. The native handler constructors
reject SQL-declared models, including the native `with_model_ref` path.

This crate is **experimental**. Add `lithair-core = "1.18"` and
`lithair-turso = "0.3"` to your application. The
[standalone application guide](https://github.com/lithair/lithair/blob/v1.15.0/docs/guides/turso-in-an-application.md)
provides a complete Cargo manifest and runnable server. Native applications have
no Turso dependency. See [RFC 235](https://github.com/lithair/lithair/blob/v1.15.0/docs/rfcs/235-hybrid-storage.md).

## Declaration and routes

`#[storage(turso)]` defaults to collection = Rust struct name and namespace =
`"default"`. For stable names and optional string equality filters:

```rust,ignore
#[storage(turso, collection = "archives_v1", namespace = "tenant-a", filters("category"))]
```

Choose a separate data directory for each registration. Keep collection/namespace
stable across renames and HTTP path changes. Changing them selects another data
partition; it does not migrate records. Selecting Turso in a directory with
native events/snapshots, or native storage in a directory with `model.db`, refuses
to start. Backend changes require an explicit migration. Filter fields must be `String` with default
serde names/serialization. `limit` and `offset` are reserved. Namespace selection
comes from trusted application code, never query parameters.

| Method | Route | Result |
| --- | --- | --- |
| GET | `/api/archives?category=work&limit=25&offset=0` | `{"data": [...], "has_more": true, "next_offset": 25}` |
| GET | `/api/archives/{id}` | The document |
| POST | `/api/archives` | Create complete model including ID; 201 after commit |
| PUT | `/api/archives/{id}` | Replace complete model; immutable ID |
| PATCH | `/api/archives/{id}` | Merge top-level fields atomically, then validate |
| DELETE | `/api/archives/{id}` | Delete; 204 with no body after commit |
| HEAD / OPTIONS | CRUD routes | Bodyless reads / method discovery |

**Since adapter 0.2.2**, successful DELETE returns `204 No Content`, matching
native model routes. Adapter versions through 0.2.1 return `200` with
`{"deleted": true}`. Clients upgrading to this change must not parse a JSON body
after a successful DELETE. Deleting a missing record still returns 404.

Writes require `application/json` and at most 1 MiB. Unknown/duplicate query
parameters and unsupported filters are errors. PATCH rejects unknown fields.
Errors distinguish invalid input (400), authorization (401/403), missing records
(404), duplicates (409), media type (415), body limit (413) and storage failure (500).
Bulk HTTP routes, count/schema/SSE subroutes and SQL endpoints are not provided.

### Pagination

Lists default to **50 SQL candidates**, with `limit=1..100` and `offset=0`
by default. They do not return the whole collection. Candidate order is primary
key order. Adapter 0.2.1 adds `has_more` and `next_offset` alongside
the existing `data` array; 0.1.0 and 0.2.0 return only `data`.

For 55 readable documents, the default first page has 50 items, `has_more: true`
and `next_offset: 50`. Request the same filter and limit with `offset=50` to read
the final 5 items, `has_more: false` and `next_offset: null`. A full final page
also has `has_more: false`; one extra SQL candidate determines continuation.

Continuation describes **SQL candidates before permission filtering**, not a
promise of further readable documents. Even an empty `data` array can have a
`next_offset`. Follow that value until it is `null`, keeping the same filter,
limit and credentials. No total is computed or exposed. Like existing offset
queries, continuation metadata can reveal the presence of unreadable candidates;
it never returns their content. Offset pagination is not a snapshot across
requests: concurrent edits can shift pages. See the
[application guide](https://github.com/lithair/lithair/blob/v1.15.0/docs/guides/turso-in-an-application.md#paginate-list-requests)
for a client loop and filter declaration examples.

## Schema versions and migrations

Opt into schema tracking with `#[storage(turso, collection = "notes", version = 1)]`.
For a model change, increase the version and declare the full ordered history,
for example `#[storage(turso, collection = "notes", version = 2, migrations(note_v2))]`.
Each callback has signature `fn(&mut serde_json::Value) -> lithair_turso::Result<()>`.
The ordinary builder migrates existing documents and records their schema in one
transaction before serving. Invalid transformations roll everything back; tracked schema drift and
downgrades fail explicitly. Existing unversioned databases are treated as version 1.

See [model evolution](https://github.com/lithair/lithair/blob/v1.15.0/docs/guides/turso-schema-migrations.md) for runnable
snippets, restart/rollback semantics and compatibility limits. This API requires
Lithair 1.12 and adapter 0.2. Native `#[schema]`, native
migration administration and backend conversion remain separate capabilities.

## Authorization

`with_models_require_session(true)` applies to SQL registrations through
`with_model` and `with_declarative_model`, in any builder order. It requires a
configured session store at startup. Cookie/Bearer precedence, cookie settings,
expiration and cross-site protections use Lithair's shared session machinery.
OPTIONS is exempt from the model session gate.

`#[permission(read = "ArchiveRead", write = "ArchiveWrite")]` uses generated
model-level `can_read`/`can_write` checks on every operation, including anonymous
requests with an empty permission list. Store a trusted `Vec<String>` under
`permissions` in a server-created session, or use the configured RBAC checker to
resolve declared permissions from the session's `role`. `with_model_full` supports
an explicit checker/store. Clients cannot supply permissions via headers or query
parameters. `public_if` read conditions still apply unless an authentication gate
requires a session first. Updates/PATCH authorize both existing and proposed states.

Model permissions are not field-level response filtering. The HTTP representation
is the model's serde representation, also used for storage. Avoid storing secrets
in a model exposed as a whole document.

## Application commands (since 0.3.0)

`Database::commands(namespace, collections)` gives trusted Rust code one SQL
transaction to read, decide and write several declared collections of one
namespace, for example an item, its operation, business event, outbox entry
and idempotency receipt. No HTTP route, session or permission list is involved;
there is no cross-backend (native/SQL) transaction.

```rust,ignore
use lithair_turso::{Decision, Write};
db.store::<Item>("tenant-a")?.prepare().await?; // typed partitions are prepared first
let commands = db.commands("tenant-a", &["items", "operations", "events", "outbox", "receipts", "policy"])?;
let reply = commands.execute(move |view| Box::pin(async move {
    // 1. current policy, 2. principal-scoped receipt, 3. revision precondition
    anyhow::ensure!(view.get("policy", &principal).await?.is_none_or(|p| p["allowed"] != false), "forbidden");
    if let Some(receipt) = view.get("receipts", &scoped_key).await? {
        anyhow::ensure!(receipt["fingerprint"] == fingerprint, "idempotency conflict");
        return Ok(Decision::Read(receipt["operation"].clone()));
    }
    let revision = view.model::<Item>(&id).await?.map_or(0, |i| i.revision);
    anyhow::ensure!(revision == expected, "revision conflict");
    Ok(Decision::Commit { writes: vec![Write::model(&item)?, Write::put("receipts", &scoped_key, receipt), /* ... */], reply })
})).await?;
```

**Isolation.** `execute` takes the shared write connection and opens
`BEGIN IMMEDIATE` before calling the decision. No other write command or store
write of the process runs until it commits or rolls back, so write decisions are
serializable. Check authorization inside the decision, **before** looking up a
receipt, so a revoked principal cannot replay. The decision must not block,
sleep or perform I/O outside `View`, and must have no external effects: rollback
cannot undo them.

**Read-only snapshots and multi-key reads.** Use `Commands::read` when a
projection only inspects committed state and never writes: it runs on a bounded
pool of `query_only` connections under `BEGIN DEFERRED`, so concurrent readers
do not queue behind one another or behind a write transaction, while each read
still observes a consistent snapshot. `View::get` and `View::get_many` reuse a
prepared primary-key statement on the transaction view, and each connection
keeps a 64 MiB lazy page-cache cap (`PRAGMA cache_size = -65536`) across
commands.

**Outcome.** The decision returns `Decision::Read(reply)` (nothing written) or
`Decision::Commit { writes, reply }`. The reply is returned only after commit.
Every write is checked before the first statement runs: 1..100 writes, declared
collections, 1..512-byte keys appearing once per collection, JSON objects within
1 MiB. A decision error (returned as `Error::Command`, downcastable to the
application's error), a panic, or any failed write rolls everything back
explicitly. Once admitted, a command completes even if its caller is dropped:
a timeout or lost response is an **unknown outcome**. Retry with the same
business key and payload; the decision resolves it through its receipt.

**Records.** Receipts, events and outbox entries are ordinary records in the
application's collections: never evicted, no TTL, no technical response cache.
The application owns their retention and deletion. Scope receipt keys by
principal, command kind and business key; the namespace scopes the tenant.
`View::list` pages a collection by key for an outbox publisher, which acknowledges
deliveries with a later command; delivery is at-least-once.

**Typed partitions.** `Write::model::<T>` runs `validate` (not the permission
hooks; the decision is the policy) and commits only if the partition was
prepared with exactly `T`'s version and schema. `View::model::<T>` has the same
check. A raw `Write::put` into a typed partition is refused. Prepare, and thus
migrate, typed models before executing commands. A schema upgrade migrates
existing documents through the ordinary migration path; application-owned
untracked collections have no schema and are never migrated.

**Durability.** SQL commit durability with `PRAGMA synchronous = FULL`. Tests
kill a writing process repeatedly and check all-or-nothing records after
reopen. Power loss and filesystem fault injection are not qualified. Backups
must copy the stopped database file: all collections of a namespace live in it.

## L1 cache (since 0.3.1)

`#[retention(memory = N, max_mb = M, ttl = "5m")]` on a `#[storage(...)]` model
keeps L1 copies of its records in this node's memory
([RFC 304](https://github.com/lithair/lithair/blob/main/docs/rfcs/304-external-storage-cache.md)).
Only point reads (`get`, `GET /api/x/{id}`) are served from copies; lists and
filters always query the database. Permission hooks run on every read, cached or
not. Bounds: `memory` (records, least recently used evicted first), `max_mb`
(encoded size) and `ttl` (maximum age of a copy). "Not found" is cached for at
most 5 seconds. The `LT_<MODEL>_MEMORY_RETENTION`, `LT_<MODEL>_MEMORY_MAX_MB`
and `LT_<MODEL>_CACHE_TTL` variables override them at deploy time. Without
`#[retention]`, nothing is cached. `memory = "<duration>"` and `#[pinned]` stay
native-only.

Writes always go to the database and evict the copies they touch (batches,
commands, migrations) as soon as the transaction ends, so a node always reads
its own writes. Application commands and the read inside a write never use
copies; `Store::get_fresh` reads the current state explicitly, and
`Store::cache_stats` reports hits, misses, evictions and resident size.

Turso is one process per file, so local invalidation is complete: copies are
never stale.

## Guarantees and limits

- Native memory-first models and SQL models coexist, each with one authority.
- Acknowledged mutations have committed. Batches commit entirely or roll back.
  Application commands extend this to several collections of one namespace.
  Programmatic access remains available via `Database::store::<T>(namespace)`.
- Keys are `(namespace, collection, id)`, bound as SQL parameters. A cloned
  `Database` shares one serialized connection; open once per file per process.
- Once admitted, writes complete even when their caller is cancelled. A timeout
  has an unknown outcome: reconcile stable IDs before retrying, and await writes
  before stopping the Tokio runtime.
- At most 100 mutations/batch, 100 candidates/page (default 50), plus one
  lookahead candidate for pagination, 1 MiB encoded
  JSON/document, 512 bytes/ID, 128 bytes/namespace or collection.
- SQL executes filtering, ordering and pagination. Permission checks then filter
  the candidate page: offset counts candidates, an empty page does not prove the
  end of data. Use `next_offset` to continue; no total is returned. Concurrent
  edits can shift offset pages.
- JSON equality may scan partition rows on disk; no indexed-filter performance
  claim or transparent memory cache. Native request paths stay unchanged.

Unsupported declarations fail at compile time: secondary indexes/uniqueness,
foreign keys, native lifecycle/audit/retention/replication, native schema migration, RBAC
owner fields, relations and HTTP serialization modes. Only `db(primary_key)` is
supported among database annotations. Unknown/duplicate storage options also fail.

A server containing SQL models refuses native clustering or native data-admin
configuration at startup: native backups/imports/history cannot represent this
backend. Native RAM metrics report zero resident items for SQL models. Native
SSE/hooks and cross-backend transactions do not apply to SQL mutations.

The exact Turso 0.7.2 binding has defaults disabled. No cloud sync, allocator
replacement or experimental engine options are requested. Do not mix SQLite and
Turso processes on a file. Ordinary restart/rollback are tested; power-loss and
filesystem fault injection plus workload benchmarks remain prerequisites for
production promotion.

`cidx run test` runs repository tests, generated HTTP/restart tests, compile-fail
diagnostics and the Turso Gherkin runner. `cidx run ci` also runs security, code
and the workspace release build. See the [runnable example](https://github.com/lithair/lithair/blob/v1.15.0/examples/advanced/hybrid-storage/README.md).
