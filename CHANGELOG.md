# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.21.2] - 2026-12-05

`lithair-core`, `lithair-macros` and `lithair-cli` 1.21.2, `lithair-turso` 0.4.0
and `lithair-postgres` 0.1.3: concurrent read snapshots, prepared statements,
page cache retention and `View::get_many` in `lithair-turso` (#323, #324), and
`rustls` migration from `ring` to `aws-lc-rs` with hybrid post-quantum TLS key
exchange (#325).

### Added

- **Concurrent read-only snapshots and multi-key lookup in `lithair-turso` 0.4.0**
  (#323, #324): `Commands::read` runs read-only snapshots concurrently on a
  bounded pool of `query_only` connections under `BEGIN DEFERRED` without
  blocking on the serializable `BEGIN IMMEDIATE` write lock. `Store::get` and
  `Store::list_page` also read from the pool. `View::get_many` fetches multiple
  deduplicated keys by reusing `View`'s prepared primary-key statement.

### Changed

- **`lithair-turso` prepared statements and page cache** (#323, #324):
  `View::get`, `View::list`, `Commands::run` and `Store` queries use cached
  prepared statements (`prepare_cached`), and connections configure a 64 MiB
  lazy page-cache cap (`PRAGMA cache_size = -65536`) with a 5 s `busy_timeout`
  so hot B-tree pages remain cached across commands.
- **Migrated `rustls` crypto provider from `ring` to `aws-lc-rs`** (#325):
  replaces deprecated `rustls::crypto::ring::default_provider()` calls across
  `lithair-core` and `lithair-postgres` with `aws_lc_rs::default_provider()`,
  enabling `X25519MLKEM768` hybrid post-quantum key exchange by default.

## [1.21.1] - 2026-11-03

`lithair-core`, `lithair-macros` and `lithair-cli` 1.21.1: native cluster peers
reuse their connections, and Raft timings can be set per node (#320).
`lithair-postgres` 0.1.2 and `lithair-turso` 0.3.1 are unchanged.

### Changed

- **Native cluster peer connections are reused** (#320): the mTLS peer
  transport keeps one HTTP/1.1 keep-alive connection per peer instead of a new
  TCP + TLS handshake per RPC, which dominated an idle cluster's CPU (about
  20 handshakes per second from heartbeats). A failed, closed or canceled
  connection is replaced; certificate pinning, body limits and deadlines are
  unchanged. Kept-alive incoming connections close after 30 s without a request.

### Added

- **Configurable native Raft timings** (#320): optional `heartbeat_interval_ms`,
  `election_timeout_min_ms` and `election_timeout_max_ms` in the node
  configuration, validated in that order. Defaults stay 100/400/800 ms.

## [1.21.0] - 2026-10-26

`lithair-core`, `lithair-macros` and `lithair-cli` 1.21.0: an observable fatal
state for native cluster nodes and a documented in-place recovery after a storage
write error (#316). `lithair-postgres` 0.1.2 and `lithair-turso` 0.3.1 are
unchanged and work with this release.

### Upgrade

- Raise `lithair-core` to `"1.21"`. No declaration or stored-file changes.
- Use `health()` instead of `ready()` where "restart required" must be told apart
  from an election.

### Added

- **Native cluster health** (#316): `NativeCluster::health()` and
  `CommandStore::health()` return `Health::Ready`, `NotReady` (transient) or
  `Stopped { cause }` after a storage write error (a full disk) or a failed
  apply, which `ready()` could not tell apart from an election. A stopped node
  recovers in place with `shutdown()` then `open()` on the same configuration,
  without a new bootstrap. The `fault-injection` feature (test builds only) adds
  `inject_storage_fault()` to test the degraded path.

## [1.20.0] - 2026-10-12

`lithair-core`, `lithair-macros` and `lithair-cli` 1.20.0 and `lithair-postgres`
0.1.2: sessions and authentication in a native cluster
([RFC 308](https://github.com/lithair/lithair/blob/v1.20.0/docs/rfcs/308-cluster-sessions.md)),
either replicated in the consensus group or shared through PostgreSQL, and a fix
for native reads racing a checkpoint. There is no 1.19 release.
`lithair-turso` is unchanged (0.3.1).

### Upgrade

- Raise `lithair-core` to `"1.20"`; `lithair-postgres` 0.1.2 requires it
  (`cargo update` selects it within `"0.1"`).
- `handle_rbac_login` and `handle_rbac_logout` take an `Arc<dyn SessionStore>`;
  an `Arc<PersistentSessionStore>` argument still coerces.
- With a shared store (`shared_authority()`), sessions keep an absolute expiry:
  they are no longer extended per request.
- `Model::sessions()` is part of the application contract: adding it to an
  existing native cluster is refused like any model change.

### Added

- **Sessions replicated in the native consensus group** (RFC 308, store A):
  declare `Model::sessions()` and pass `NativeCluster::session_store()` to
  `with_sessions`. Sessions live in the cluster's replicated, checkpointed state
  with no external dependency: logins and logouts are consensus writes, only the
  ready leader authorizes, and sessions survive failover and restarts. Where the
  store cannot answer (follower, no quorum), RBAC login, logout, validation and
  the session gate return 503 with `Retry-After` instead of 401, through the new
  `session::SessionStoreUnavailable` error.

- **PostgreSQL session store** (RFC 308, store B): `lithair_postgres::PostgresSessionStore`
  keeps sessions in the `lithair` schema, shared by every node (`shared_authority`).
  Any node authorizes, a logout or revocation holds everywhere at once, and
  expiry is compared with the database clock. Next to a native cluster it enables
  RBAC, OIDC, route guards and the session gate, and authentication keeps working
  after the native quorum is lost.

- **Any session store, and shared stores in a native cluster** (RFC 308 step 1):
  the session gate, route guards, model handlers and RBAC now accept any
  `SessionStore`, not only the built-in shapes. A custom store passed to
  `with_sessions` no longer fails startup with `with_models_require_session`.
  New `SessionStore::shared_authority()` (default `false`): a server with
  `with_native_cluster` now accepts sessions, RBAC, route guards,
  `with_models_require_session` and custom routes when the store is shared.
  The session gate covers native consensus routes, and shared stores keep an
  absolute expiry. RBAC uses a shared store registered with `with_sessions` in
  either builder order. `handle_rbac_login` and `handle_rbac_logout` take an
  `Arc<dyn SessionStore>` (an `Arc<PersistentSessionStore>` still converts).

### Fixed

- **Native reads no longer race a checkpoint** (#313): a `CommandStore::read`,
  `ready()` or native HTTP read arriving while a successful checkpoint was being
  saved could be refused with `native apply unavailable`, as if the apply had
  failed (seen after SIGKILL recovery). The barrier now waits for a checkpoint in
  progress, within its deadline. A failed or interrupted checkpoint still
  refuses reads and writes until the node is reopened.

## [1.18.0] - 2026-10-03

`lithair-core`, `lithair-macros` and `lithair-cli` 1.18.0, `lithair-turso` 0.3.1
and `lithair-postgres` 0.1.1: one shared HTTP handler for external storage models
(RFC 296 phase 3) and an opt-in L1 cache for them
([RFC 304](https://github.com/lithair/lithair/blob/v1.18.0/docs/rfcs/304-external-storage-cache.md)).
Both adapters now require core 1.18. Models without `#[retention]` behave
exactly as before.

### Added

- **L1 cache for external storage models** (RFC 304):
  `#[retention(memory = N, max_mb = M, ttl = "5m")]` on a Turso or PostgreSQL
  model keeps copies of its records in memory and serves point reads from them.
  Permission hooks run on every read. Writes evict the copies they touch after
  the transaction ends. On PostgreSQL, writes publish a transactional
  `pg_notify` that every node's listener applies within milliseconds; a lost
  listener flushes and disables caching until it reconnects, and a migration
  flushes the partition everywhere. TTL-only caching is an explicit opt-in
  (`PostgresConfig::with_ttl_only_cache`). New `Store::get_fresh` and
  `Store::cache_stats`; core gains `DocumentCache` and `CachePolicy`. The
  parity test requires identical outcomes with and without cache.

### Changed

- **One HTTP handler for external document stores** (RFC 296 phase 3): the
  generated routes of Turso and PostgreSQL models now come from
  `lithair_core::app::document_handler`, behind the new `DocumentStore` trait
  that both adapters implement. A parity test runs one scenario through that
  trait on both backends and requires identical outcomes. Routes, status codes,
  sessions, permissions and pagination are unchanged.

### Upgrade

- Raise `lithair-core` to `"1.18"` together with `lithair-turso` 0.3.1 or
  `lithair-postgres` 0.1.1 (`cargo update` selects them within `"0.3"` /
  `"0.1"`). No declaration changes are needed.
- `#[retention]` is now accepted on `#[storage(turso)]` and
  `#[storage(postgres)]` models, where it enables the L1 cache. On those models,
  `memory = "<duration>"` is refused (use `ttl`), and `ttl` is refused on native
  models.
- On PostgreSQL every write publishes a cache notification, whether or not a
  model is cached; this adds a small per-write cost.

## [1.17.0] - 2026-10-02

PostgreSQL storage ships as the new experimental `lithair-postgres` 0.1.0,
alongside `lithair-core`, `lithair-macros` and `lithair-cli` 1.17.0, following
[RFC 296](https://github.com/lithair/lithair/blob/v1.17.0/docs/rfcs/296-postgres-storage-tiers.md).
`lithair-postgres` requires core 1.17. `lithair-turso` is unchanged at 0.3.0.
Applications that use neither adapter gain no dependency.

### Added

- **`lithair-postgres` 0.1** (experimental, RFC 296): PostgreSQL document
  storage with the same surface as `lithair-turso` (`#[storage(postgres)]`,
  typed stores, generated routes, migrations, application commands), shared by
  any number of Lithair processes. TLS is mandatory and verified; every
  transaction is `SERIALIZABLE` and replayed on conflict, so command decisions
  are `Fn`. Lithair owns its `lithair` schema and upgrades it under an advisory
  lock. Qualified against PostgreSQL 17 by a new cidx `postgres-test`
  container.
- **PostgreSQL models next to a native cluster** (RFC 296, Q5): a server with
  `with_native_cluster` now accepts models whose authority is shared by every
  node (`#[storage(postgres)]`, declared through the new
  `HttpExposable::shared_external_storage`). Any node serves them, without Raft
  leadership or quorum. Local models and routes overlapping the cluster are
  still refused, and `/info` lists both kinds of routes.
- `#[storage(..., durable)]` (RFC 296, R4): durable models require an external
  authority; declaring it on native or Turso storage fails at compile time.
- [RFC 296](docs/rfcs/296-postgres-storage-tiers.md): storage tiers
  (authority, copies, durability).

### Fixed

- **Native store reopen after shutdown** (#300): `NativeCluster::shutdown` (and
  `CommandStore::shutdown`) now releases the OpenRaft directory lock before
  returning, as documented. OpenRaft tasks still holding a store handle after
  shutdown used to make an immediate reopen fail intermittently. Straggling
  handles can no longer write.

### Upgrade

- New `HttpExposable::shared_external_storage()` has a default (`false`);
  hand-written implementations need no change.
- `#[storage(postgres)]` is a new backend keyword. The derive generates
  `::lithair_postgres` paths, so the application must depend on
  `lithair-postgres`.

## [1.16.1] - 2026-09-30

Custom route pattern fix for `lithair-core`, `lithair-macros` and `lithair-cli`
1.16.1. `lithair-turso` is unchanged at 0.3.0.

### Fixed

- **Custom route patterns** (#293): the `with_route_async` example used a
  `/api/jobs/:name/run` route that never matched (named parameters were never
  supported). The example now uses `/api/jobs/*/run` and validates the segment
  in the handler, and an HTTP test runs it. `build()` refuses a custom route
  with a `:name` segment instead of silently answering 404. Suffix wildcards
  now stop at segment boundaries: `/files/*` and `/files/**` no longer match
  `/filesx`, and `/files/*` no longer matches `/files` itself (`/files/**`
  still does). The supported patterns are documented on `with_route`.

### Upgrade

- A custom route registered with a `:name` segment now fails at `build()`/`serve()`
  with a message pointing to `*`. Such routes never matched a substituted path;
  replace them with `*` and read the segment from `req.uri().path()`.
- A route ending in `/*` no longer matches the bare prefix (`/files/*` vs
  `/files`); use `/files/**` to include it. No wildcard crosses a segment
  boundary any more (`/files/*` vs `/filesx`).

## [1.16.0] - 2026-09-30

OpenID Connect login for custom handlers ships with `lithair-core`,
`lithair-macros` and `lithair-cli` 1.16.0 behind the opt-in `oidc` feature.
`lithair-turso` is unchanged at 0.3.0. Builds without the feature gain no
dependency.

### Added

- **OpenID Connect login for custom handlers** (#288, opt-in feature `oidc`):
  `Oidc::discover` + `with_oidc` serve an authorization code flow with PKCE S256,
  state, nonce, a browser-bound single-use login attempt and a fresh `HttpOnly`
  `__Host-` session with absolute expiry. Custom handlers call
  `oidc.identity(&req)` / `oidc.require(&req)` for a verified `(issuer, subject)`
  only; provider claims never become permissions and provider tokens are
  discarded. Bearer tokens, identity headers and bodies cannot change the
  subject; unsafe methods require the application's `Origin`. Provider HTTP is
  TLS-only, redirect-free, time- and size-bounded; keys are refetched on
  rotation. See the
  [OIDC guide](https://github.com/lithair/lithair/blob/v1.16.0/docs/features/security/oidc.md).

### Changed

- CI (#289): cidx 3.7.0; Rust phase caches no longer restore the previous
  cache after a key change, so `target/` stops growing with every version bump.

### Fixed

- Native command consensus tests retry transient quorum refusals with the same
  business key, as clients are documented to (#291). No runtime change.

### Security

- `oidc` pulls `rsa` 0.9 through `openidconnect`, which carries RUSTSEC-2023-0071
  (Marvin). It affects private-key operations only; the relying party verifies
  signatures with public keys. The advisory is ignored with that justification.

## [1.15.0] - 2026-09-29

Atomic application commands for SQL storage ship with `lithair-turso` 0.3.0,
alongside `lithair-core`, `lithair-macros` and `lithair-cli` 1.15.0. Core, macros
and CLI have no functional change since 1.14.0; they are versioned together.
The adapter still requires core 1.12 or later.

### Added

- **Turso application commands** (#285): `lithair_turso::Database::commands`
  gives trusted code one `BEGIN IMMEDIATE` transaction to read current policy,
  receipts and records, decide, and atomically write several declared
  collections of one namespace (state, operation, event, outbox and receipt
  together). Decision errors, panics and invalid writes roll back everything;
  typed writes are checked against the prepared model schema. Tests cover
  concurrent keys and revisions, revocation before replay, namespace isolation,
  dropped callers and repeated process kills. See the
  [adapter README](https://github.com/lithair/lithair/blob/v1.15.0/lithair-turso/README.md#application-commands-since-030).

### Changed

- CI (#283, #284): the Build phase release-builds only the published crates,
  the workflow is generated by cidx 3.6.0, Rust phases cache `target/`, and
  superseded PR runs are cancelled. The GitHub Build job went from ~25 to ~2
  minutes and Test from ~21 to ~9.

### Upgrade

- **`lithair-turso` 0.3.0 is a 0.x minor bump**: change the requirement to
  `"0.3"`; `cargo update` does not cross it. `Error` gains a `Command` variant,
  so exhaustive matches need a new arm. Declarations and stored data are unchanged.

## [1.14.0] - 2026-09-29

Atomic application commands on the native consensus runtime ship with
`lithair-core`, `lithair-macros` and `lithair-cli` 1.14.0. The unchanged
`lithair-turso` adapter remains at 0.2.2. Existing model stores and their
checkpoints are unchanged; the new API is opt-in behind `cluster,tls`.

### Added

- **Atomic application commands** (#280): `cluster::native::commands::CommandStore`
  is a trusted Rust API on the three-voter native runtime. An application callback
  sees a quorum-consistent `View` and returns either a read-only decision or one
  batch of writes across declared collections, committed atomically at a single
  group revision. State, events, outbox entries and durable business receipts
  commit together and survive log compaction, snapshot catch-up, failover and
  cold restart. Stale revisions, invalid or oversized batches change nothing.
  No HTTP routes or authentication are generated. See the
  [application command guide](https://github.com/lithair/lithair/blob/v1.14.0/docs/features/state-engine/application-commands.md).
- Unit crash-boundary, three-node integration, Gherkin and Probatum/Compose
  qualification for atomic commands, receipt retention and policy revocation.

## [1.13.0] - 2026-09-27

Native persistence hardening, bounded frontend persistence and an experimental
three-node native model runtime ship with `lithair-core`, `lithair-macros` and
`lithair-cli` 1.13.0. The unchanged `lithair-turso` adapter remains at 0.2.2.
Single-node model declarations remain unchanged; clustering stays opt-in.

### Added

- **Native model consensus** (#276): `NativeCluster` connects declarative CRUD
  to three OpenRaft voters through dedicated mTLS peer connections. Writes require
  quorum commitment and durable leader application; reads use a fresh quorum
  barrier. Followers and isolated leaders return 503. Stable model identities,
  application/schema binding and retained `Idempotency-Key` results cover retries
  across leader changes and restarts. See the
  [native cluster guide](https://github.com/lithair/lithair/blob/v1.13.0/docs/features/state-engine/native-cluster.md).
- Durable OpenRaft logs, votes, snapshots and compaction; persistent node/cluster
  identity and explicit one-time bootstrap (#252, #254, #256, #258). Optional
  `lithair-cli --features cluster-ops` provides offline provisioning, inspection
  and bootstrap preflight (#260).
- Three-node Probatum/Docker Compose qualification (#262, #276), including native
  CRUD, acknowledged data after leader death, retry after a lost response,
  minority refusal, snapshot catch-up and cold restart. The gate also retains
  the lower-level consensus checks: 13 checks in total, alongside Rust and Gherkin
  regression suites. These are separate processes on one host, not three-VM or
  physical power-loss qualification.

### Fixed

- **Frontend journal growth and restart memory** (#278, closes #277): unchanged
  directory loads, reloads and asset updates no longer append duplicate content.
  Startup streams legacy JSON history and compacts it into a checked checkpoint;
  subsequent compaction bounds retained history. MIME metadata, deletion tombstones,
  offline removals and host isolation survive restart. Hot serving stays in memory.
- Native SCC mutations now share one ordered path for candidate preparation,
  uniqueness, indexes, journal acknowledgement and publication (#266). Bucket
  contention no longer appears as a missing record. Updates to evicted records
  reconstruct their complete durable state before applying changes, or fail without
  publishing a partial record (#272).
- Generated native HTTP mutations flush their journal before publishing state or
  notifying clients (#268). Concurrent PATCH and unique checks are ordered;
  storage failures propagate and stop subsequent writes. Admitted mutations finish
  even if the caller disconnects. PATCH is also registered by `with_handler` and
  `with_model_ref`.
- Native snapshots and compaction atomically select checked journal generations
  (#270). Recovery restores a checkpoint plus its uncovered suffix, preserves
  evicted records and refuses corrupt or missing selected files. Process-death
  regressions cover checkpoint publication and reclamation boundaries.

### Upgrade and limits

- Use `lithair-core = "1.13"` and update an explicit `lithair-macros` dependency
  to `"1.13"`; existing `"1.12"` caret requirements can select this release with
  `cargo update`. Turso declarations and SQL files need no migration for this
  release; `lithair-turso = "0.2.2"` remains compatible.
- **Back up each complete stopped model/frontend data directory before upgrading.**
  Frontend history is adopted automatically; do not delete `events.raftlog` by hand.
  After checkpointing, backups must include `state.raftsnap` and its selected
  `native-journal-*.raftlog`, plus the remaining metadata. Older binaries cannot
  safely reopen the new checkpoints: downgrade requires a pre-upgrade backup.
  See [native checkpoints](https://github.com/lithair/lithair/blob/v1.13.0/docs/features/state-engine/native-checkpoints.md)
  and [frontend persistence](https://github.com/lithair/lithair/blob/v1.13.0/docs/features/frontend/overview.md#persistent-assets-and-reloads).
- Native HTTP handlers now reject `LT_OPT_PERSIST=1`, whose legacy writer cannot
  acknowledge durable flushes. Frontend persistence always uses synchronous JSON,
  independently of model binary/optimized settings. Native HTTP appends still
  default to OS flushes: enable `LT_FSYNC_ON_APPEND=1` to request fsync. Checkpoint
  publication always syncs. Bulk operations and frontend directory reloads may
  commit a prefix; they are not multi-record transactions.
- Low-level `Engine::new` and SCC replay/cold recovery now require
  `DeserializeOwned` in addition to serialization. Declarative models already
  satisfy this. Direct SCC users must run `replay_events` with their complete
  application event decoder before mutating evicted records, including after
  opening an empty store. Low-level queued acknowledgements remain distinct from
  persistence completion; see the
  [SCC contract](https://github.com/lithair/lithair/blob/v1.13.0/docs/features/state-engine/scc2.md).
- The new native cluster runtime is **experimental**, separate from legacy
  `with_raft_cluster`. It does not import standalone stores or replicate Turso,
  sessions or RBAC. Admin HTTP/UI, hooks and unsupported model declarations are
  rejected. Membership and schemas remain fixed; rolling upgrades are not
  qualified. It writes a complete checkpoint per applied batch, capped at 48 MiB,
  and retains the last 256 distinct committed results for idempotent retries.
  This release does not yet provide the complete mixed-backend website deployment.

## [1.12.2] - 2026-09-17

Corrective release with `lithair-core`, `lithair-macros` and `lithair-cli`
1.12.2, and the experimental `lithair-turso` adapter 0.2.2. The adapter retains
compatibility with core 1.12.0.

### Fixed

- Generated Turso DELETE routes (#246) now return `204 No Content` with an empty body,
  matching native model routes, after the SQL transaction commits. Previous
  adapter versions returned `200` with `{"deleted": true}`; clients must stop
  parsing a JSON body on successful deletion. Missing records still return 404.
  Model declarations and database files need no migration.

### Upgrade

Applications already using `lithair-turso = "0.2"` can run
`cargo update -p lithair-turso`. Require `lithair-turso = "0.2.2"` to guarantee
the new DELETE contract. A successful deletion has no JSON response body;
clients should check the status instead of reading `deleted` or calling
`response.json()`. Native DELETE responses are unchanged.

## [1.12.1] - 2026-09-16

Corrective release with `lithair-core`, `lithair-macros` and `lithair-cli`
1.12.1, and the experimental `lithair-turso` adapter 0.2.1. The adapter retains
compatibility with core 1.12.0; existing declarations and database files need no
migration for this update.

### Fixed

- Turso HTTP lists (#244) now include `has_more` and `next_offset` alongside `data`,
  so a collection larger than the default 50-candidate page has an explicit
  continuation. The final page returns `false` / `null`, including an exactly
  full final page. Continuation counts SQL candidates before permissions, so
  empty authorized pages can still have a next offset. The 100-candidate limit
  remains, with one lookahead candidate and no full count scan.
- The Turso application guide documents pagination when migrating native
  clients, `serde(default)` restrictions on SQL filter fields and the session
  guard fixes already shipped for applications upgrading from Lithair 0.12.

### Upgrade

Applications already using `lithair-core = "1.12"` and `lithair-turso = "0.2"`
can run `cargo update`. Require `lithair-turso = "0.2.1"` to make pagination
metadata a minimum dependency guarantee. Versions 0.1.0 and 0.2.0 return only
`data`; clients should follow `next_offset` until `null`, keeping the same
limit, filter and credentials. The metadata describes SQL candidates before
permission filtering, not the number of readable documents. See the
[pagination guide](https://github.com/lithair/lithair/blob/v1.12.1/docs/guides/turso-in-an-application.md#paginate-list-requests).

## [1.12.0] - 2026-09-16

Declarative Turso document migrations are available with `lithair-core`,
`lithair-macros` and `lithair-cli` 1.12.0, and the experimental
`lithair-turso` adapter 0.2.0.

### Added

- **Versioned Turso models** (#242, closes #241): declare
  `#[storage(turso, collection = "notes", version = 2, migrations(note_v2))]`
  and keep ordinary `with_model` / `with_declarative_model` registration.
  Startup applies ordered Rust JSON transformations and validates the results
  before serving. Document changes and schema metadata commit atomically per
  namespace/collection; invalid transformations and callback panics roll back.
- Schema metadata rejects tracked same-version declaration changes, downgrades
  and operations through stale model handles. Existing 0.1 files are adopted
  as version 1; empty partitions initialize directly at the declared version.
- Bounded primary-key pages preserve fields unknown to the current Rust model.
  Repository callers can explicitly await `Store::prepare()`; operations also
  prepare lazily, retaining the adapter's admitted-write cancellation semantics.

### Migration notes

- Use `lithair-core = "1.12"` and `lithair-turso = "0.2"`; update an explicit
  `lithair-macros` dependency to `"1.12"` too. Adapter 0.2 requires core 1.12.
  Changing a `"0.1"` manifest requirement is necessary before `cargo update`
  can select adapter 0.2. Exhaustive matches on the adapter's `Error` enum must
  handle the new `Schema` variant.
- Unversioned declarations remain usable. Keep the existing collection, namespace
  and data directory when adopting versions; changing them selects another
  partition. Keep the complete ordered migration history and use deterministic
  callbacks without external side effects. See the
  [schema migration guide](docs/guides/turso-schema-migrations.md).
- Old binaries using adapter 0.1 ignore schema metadata and must not reopen an
  upgraded database. Rollback requires a compatible application or restoring
  pre-upgrade data. Native migration administration and backups do not cover
  SQL models. The adapter remains experimental; this release does not add
  process/filesystem fault-recovery guarantees or backend conversion.

## [1.11.1] - 2026-09-16

Corrective release for native model persistence. `lithair-core`, `lithair-macros`
and `lithair-cli` move to 1.11.1; the compatible experimental `lithair-turso`
adapter remains at 0.1.0.

### Fixed

- Native model replay now applies `Deleted` events instead of reinserting their
  payloads (#239, closes #238). Deletions survive restart, including after a
  snapshot and with retention enabled; on-demand warm reads stop at deletions.
- Replicated deletions of evicted records now write a `Deleted` event, so these
  records also remain deleted after restart.
- Native model event types and generated event IDs use the unqualified model
  name. Historical crate/module-qualified events remain readable without log
  rewriting or hash-chain changes. See the
  [native event contract](docs/modules/storage/event-sourcing.md#native-declarative-model-events)
  for model renames and recovery when an older version already compacted the log.

## [1.11.0] - 2026-09-16

Declarative embedded SQL storage is now available to downstream applications:
use `lithair-core = "1.11"` with the separately versioned, experimental
`lithair-turso = "0.1"` adapter.

### Added

- **Opt-in Turso model storage** (#236, closes #235): add `#[storage(turso)]`
  to a `DeclarativeModel` and register it with the usual `with_model` call.
  Lithair opens the database and generates CRUD routes, including atomic PATCH,
  validation, session authentication and model permission checks. SQL storage
  supports committed writes, atomic bounded batches, string equality filters,
  pagination and namespace isolation. Native memory-first models remain the
  default and do not depend on the Turso driver.
- **`lithair-turso` 0.1.0 on crates.io**: the optional adapter has its own
  experimental version series and uses Turso 0.7.2 with default features
  disabled. See the [application guide](docs/guides/turso-in-an-application.md)
  for dependencies and a complete declarative server.
- **Reserved-listener startup** (#233, closes #207): applications and tests
  can supply an already-bound listener to `serve_with_listener`, retaining the
  reserved socket through startup and exposing its actual address.

### Changed

- Release publishing includes the Turso adapter and reads each crate's own
  version, so reruns correctly skip both published 1.x and 0.x crates.

### Migration notes

- Existing native models keep their storage. Selecting a new backend does not
  migrate existing data; backend changes over an existing model directory are
  rejected. Keep one authority and a separate data directory per model.
- SQL models do not support native data-admin/backups, clustering, history,
  retention, SSE or native schema migration. Unsupported declarations and
  incompatible server configuration fail explicitly. This first adapter release
  is intended for application trials and feedback; fault-recovery qualification
  and workload measurements remain work for production promotion.

## [1.10.0] - 2026-09-08

This release protects cookie-authenticated mutations against cross-site
requests and makes frontend asset deletion effective and persistent.

### Security

- **Cross-site checks for cookie-authenticated mutations** (#226, closes
  #225): session-gated model writes, route guards, RBAC logout and MFA
  mutations reject cross-site requests with HTTP 403. `Sec-Fetch-Site` is
  checked first, with an Origin/Referer-to-Host check when it is absent.
  Bearer-authenticated requests and OPTIONS remain exempt; native clients
  without these browser headers remain supported. A rejected logout does
  not delete the session or clear its cookie.

### Fixed

- **Frontend asset deletion** (#229, closes #227): `delete_asset()` now
  flushes a deletion event before removing content from the serving engine.
  Startup replays asset events and deletions, including existing journals,
  so withdrawn assets stay absent after restart. Repeated deletion is
  idempotent, recreation at the same path is supported, and asset listings,
  counts and cached metadata reflect the changes. Directory reloads also
  persist their updates and removals. Storage errors propagate to callers.

### Changed

- **cidx is the CI and PR entry point** (#231, closes #230): duplicate Task
  validation/pipeline targets are removed. Task remains available for
  examples, demos, benchmarks, documentation and dedicated BDD helpers;
  install it with `./scripts/setup.sh --with-task`. Contributor guides,
  agent instructions and VS Code tasks now use the same workflow, including
  a draft PR before implementation. See the
  [command migration table](docs/internal/CI_WORKFLOW.md#migrating-from-task).

### Migration notes

- Cookie cross-site enforcement is enabled by default. Applications that
  intentionally use cookie-authenticated requests from another site must
  review this policy before upgrading. The explicit opt-out is
  `[sessions] cross_site_check = "Off"`, `LT_SESSION_CROSS_SITE_CHECK=Off`,
  or `CookieConfig.cross_site_check = CrossSiteCheck::Off`. See
  [session security](docs/features/sessions.md#cross-site-request-check-csrf).
  Struct literals that enumerate all `CookieConfig` fields must add the
  new field or use `..Default::default()`.
- `FrontendEngine::new` now restores persisted assets instead of starting
  empty and fails on invalid asset events. Asset deletion journals are
  consumed by the new replay path; deploy this version for applications
  that rely on withdrawal surviving restart.

## [1.9.0] - 2026-08-17

The browser-session release. The framework's own login now works from a
browser the way a project built on Lithair expects — the login sets a
session cookie, the gate and guards accept it, logout clears it — and the
session layer that this exposed as a pile of fragments (seven authorities
for the cookie name, config knobs read but never applied, a cleanup task
that never ran on the RBAC path) is unified around one source of truth.
Every session/cookie option now does what its documentation says.

### Breaking (minor, with migration)

- **The default session cookie name is `session_token` everywhere.**
  `CookieConfig::default().name` (used by `SessionMiddleware`) was
  `session_id` while the RBAC login, the model gate and the route guards
  already used `session_token`; a project combining both had a split-brain
  session. Apps that relied on the old middleware default and cannot
  change their clients set it back explicitly:
  `SessionConfig::default().with_cookie_name("session_id")`.
- **`SessionMiddleware` now prefers `Authorization: Bearer` over the
  cookie when both are present** (it delegates to the same extractor as
  the gate and guards, which always had that order).
- **`with_rbac_config` must be called inside a tokio runtime** (it now
  starts the session cleanup task, like `with_sessions(SessionManager::new(..))`
  always did). Outside one it fails fast with a message naming the fix
  instead of tokio's opaque "no reactor running". Every `#[tokio::main]`
  / `#[tokio::test]` caller is unaffected.

### Added

- **The RBAC login issues a session cookie, and logout accepts one**
  (#220, closes #219): `POST {auth}/login` still returns the token in the
  JSON body and now also sets `Set-Cookie: session_token=<id>; Path=/;
  Max-Age=<session_duration>; Secure; HttpOnly; SameSite=Lax`. Logout
  reads the Bearer header *or* the cookie and clears it with identical
  attributes and `Max-Age=0`. Bearer clients ignore `Set-Cookie`; nothing
  that worked before stops working.
- **`CookieConfig` is the single cookie authority** (#221):
  re-exported as `lithair_core::session::CookieConfig`, it drives both
  emission (login/logout via `SessionCookie::build_set_cookie` /
  `build_delete_cookie`, previously dead code) and extraction (one
  extractor for the model gate, route guards, `/auth/validate`, logout
  and `SessionMiddleware`). Configurable via TOML `[sessions]` / env
  (`LT_SESSION_COOKIE_SECURE`, `_HTTPONLY`, `_SAMESITE`, `_ENABLED` — all
  read before, none applied) and programmatically via the new
  `LithairServerBuilder::with_session_cookie(CookieConfig)`; precedence
  builder > env > TOML > defaults (`Secure`, `HttpOnly`, `SameSite=Lax`,
  `Path=/`). `SameSitePolicy` gains `Default` (`Lax`).
- **`__Host-` cookie prefix, opt-in** (#221): `CookieConfig { host_prefix:
  true, .. }` names the cookie `__Host-session_token`, forces `Secure` and
  `Path=/`, and refuses a `Domain` at build time — closes same-name cookie
  shadowing from sibling subdomains and slot-sharing between servers on
  one host. Candidate default for 2.0.
- **Bearer-only mode**: `LT_SESSION_COOKIE_ENABLED=false` (or
  `CookieConfig { enabled: false }`) makes the login skip `Set-Cookie`
  and the extractors ignore cookies.
- **Sessions BDD suite** (#223): `cucumber-tests/features/core/sessions.feature`
  — browser login → cookie-only gated request → logout → 401 — runs in the
  per-PR cidx test phase (`task bdd:sessions`). The repo had no
  session/cookie scenario before.

### Fixed

- **Logout is idempotent and expiry-aware** (#222): the clearing
  `Set-Cookie` is sent on every response, including the 401s (a browser
  holding a dead `HttpOnly` cookie can now log out of it); when Bearer and
  cookie carry different tokens both sessions are deleted; `/auth/validate`
  and logout use `get_live_session`, so an expired session is no longer
  reported `valid: true` — expired entries are swept opportunistically.
- **RBAC sessions are cleaned up** (#222): `with_rbac_config` wraps its
  store in a `SessionManager`, so `cleanup_expired` finally runs on that
  path and `LT_SESSION_CLEANUP_INTERVAL` takes effect (it was read and
  inert). `ServerRbacConfig::session_duration` remains the single truth
  for the RBAC path — session lifetime and cookie `Max-Age` — while
  `SessionsConfig::max_age` applies to the `with_sessions` /
  `SessionMiddleware` path; both are documented as such.
- **Startup banner reported `RBAC: disabled` with RBAC mounted**: nothing
  ever set `config.rbac.enabled`; `with_rbac_config` now does (found by
  the sessions BDD).
- **Docs that did not compile or matched nothing** (#223): the
  getting-started session/RBAC snippets called methods that do not exist
  on `SessionManager` and awaited a sync constructor — rewritten and
  compiled; `docs/configuration-reference.md` cited three phantom builder
  methods; example 06's README told the browser to send `session_id`;
  the RBAC patterns doc described a Bearer-only logout. `cargo doc
  -p lithair-core` is warning-free again.

### Removed

- Dead session code (#223): `session/lithair_store.rs` (444 lines never
  compiled — no `mod` declaration anywhere), three unused event
  deserializers, `LoginResponse`, `SessionMiddleware.config`. Net −253
  lines across the PR; no `#[allow(dead_code)]` left in `session/` or
  `rbac/`.

## [1.8.0] - 2026-08-16

The consumer-driven release: everything here came from building a real
site on Lithair. Applications can now react to model mutations in native
Rust, move the login surface off its guessable default path, and count on
panic isolation holding in release builds — plus a docstring that finally
tells the truth about browser sessions. API surface is additive only
(`on_mutation`, `with_auth_path`); no breaking change, no on-disk format
change.

### Added

- **Native Rust hook for model mutation events** (#213, closes #70):
  `LithairServerBuilder::on_mutation(model, hook)` registers a
  `Fn(ModelChangeEvent) + Send + Sync` callback that receives the same
  create/update/patched/delete payload as the SSE stream, from the same
  per-model broadcast channel — one event path, a second (native) sink.
  Hooks run on their own background tasks (drained on graceful shutdown
  via the #115 machinery): the write path only performs the pre-existing
  non-blocking `broadcast::send`, so a slow hook lags and drops its own
  events rather than stalling a request, and a panicking hook is caught,
  logged and kept alive. Registering a hook does **not** expose the HTTP
  `GET /api/{model}/stream` route — that still requires `with_sse(true)`.
- **Configurable authentication path** (#217, closes #216):
  `LithairServerBuilder::with_auth_path(prefix)` moves all eight auth
  routes — `login`/`logout`/`validate` from `with_rbac_config` and
  `mfa/{status,setup,enable,disable,verify}` from `with_mfa_totp` — off
  their well-known `/auth` default (an unauthenticated oracle for
  wordlists, the `/wp-admin` shape). Default stays `/auth`; a trailing
  slash is normalized. The routes register as `with_rbac_config` /
  `with_mfa_totp` run, so call `with_auth_path` first: a late call is not
  a silent no-op — the builder warns, naming the prefix the routes
  actually live at. Builder-time warnings are now deferred to `serve()`
  (`deferred_warnings`, generalizing the former config-load warning).

### Fixed

- **Panic isolation now holds in release builds** (#215): the release
  profile set `panic = "abort"`, which silently turned every isolated
  panic — tokio task boundaries, the new mutation-hook `catch_unwind` —
  into a whole-process crash in production while the dev-profile test
  suite stayed green. The setting is removed, and a meta-test
  (`release_profile_test`) locks the invariant at its source, failing if
  `panic = "abort"` reappears in `[profile.release]` or `[profile.ci]`.
  Found by the verification review of #213.
- **Session gate docs name both transports** (#214, closes #212): the
  `with_models_require_session` docstring claimed Bearer-only; the shared
  extractor also accepts `Cookie: session_token=<id>` (tried after
  Bearer), which is what lets a browser drive gated `/api/*` endpoints
  with no extra wiring. `cargo doc -p lithair-core` is warning-free again
  (a dangling `[from_arc]` link and a private-item link fixed).

## [1.7.0] - 2026-08-15

The self-publishing release: pushing a `v*` tag now ships everything —
GitHub Release and crates.io — with no manual step left. No library code
changes; the 1.7.0 crates are behaviorally identical to 1.6.0. This
release exists to exercise the new pipeline end to end.

### Added

- **crates.io publishing from the release workflow** (#209): a tag-gated
  `publish` job in `release.yml` publishes `lithair-macros` →
  `lithair-core` → `lithair-cli` in dependency order from the clean tag
  checkout. Idempotent — versions already in the sparse index are skipped,
  so a rerun after a partial failure finishes cleanly. Checkout uses
  `persist-credentials: false`; the token lives only in the
  `CARGO_REGISTRY_TOKEN` secret.

### Changed

- **Multi-agent & release discipline documented in CLAUDE.md** (#210):
  process rules from the v1.6.0 release retrospective — terminal state
  operations belong to one owner, agents report rather than instruct, and
  external-state claims are verified at the source.

## [1.6.0] - 2026-08-15

A single-feature release for real-world consumers: a site can now own its
404 page. Motivated by the first production consumer (a blog engine), which
had to bypass `FrontendServer` entirely to serve its own 404. Additive only —
the new miss behavior is opted into by the mere presence of the asset; no
breaking change, no on-disk format change.

### Added

- **`FrontendServer` serves the site's own `/404.html` on a miss** (#206):
  GitHub-Pages-style convention — a site that stores an asset at `/404.html`
  gets it back on any miss, with the 404 status preserved and the asset's own
  MIME type respected (including an explicit `set_mime_type` from #197).
  Resolution is vhost-aware: the `/404.html` of the virtual host that owns
  the request wins (via a new internal `AssetServer::owning_base_path`), with
  the root site's page as the site-wide fallback. The built-in fallback page
  is unchanged when no `/404.html` exists, and a direct `GET /404.html`
  still answers 200.

## [1.5.0] - 2026-08-14

The usable-from-crates.io release: `#[server(main)]` — the framework's
front door — did not compile for any external consumer, and now it does,
locked down on three layers of tests so it can never silently regress
again. The graceful-shutdown promise from #112 also becomes real:
background tasks are drained, connections joined within a configurable
deadline, and handlers no longer leak an orphan task each. API surface
additive only (`strict_host_routing`, `with_shutdown_grace`); no breaking
change, no on-disk format change. One hardening worth naming honestly:
`#[server(distributed)]` without `cli` now fails at compile time with a
clear diagnostic instead of silently generating a single-node binary — a
compile error replacing a broken artifact, not a breaking change.

### Added

- **`LithairServerBuilder::strict_host_routing()`** (#202): opt-in
  strict host routing — when virtual hosts are declared without a default
  and the request's Host matches none of them, the server answers
  421 Misdirected Request (RFC 9110) instead of falling through to a 404.
- **`LithairServerBuilder::with_shutdown_grace(Duration)`** (#204):
  configurable drain deadline for graceful shutdown (default 5s).
- **First Criterion benchmark** (#201): `task bench:host-router` measures
  vhost lookup — confirmed O(1), ~33-50 ns/lookup from 1 to 1000 vhosts.

### Fixed

- **`#[server(main)]` / `#[server(main, cli)]` compiles for external
  consumers** (#203): the generated `main()` still called
  `serve_on_port()` from a trait removed in #163, and emitted relative
  `clap::` / `tokio::` paths that broke the zero-direct-dependency
  contract (#66) — no crates.io consumer could compile it. The macro now
  inlines the `LithairServer` wiring directly and resolves its
  dependencies through `::lithair_core::__private::{clap, tokio}`
  aliases. Locked down on three layers: token-level macro tests, trybuild
  compile-fail cases with pinned `.stderr`, and an end-to-end workspace
  example (`examples/12-server-main-cli`). Also: `distributed` without
  `cli` is now rejected at compile time with a clear diagnostic (before:
  a single-node binary was silently generated).
- **Graceful shutdown actually drains** (#204, follow-up to #112):
  internal background tasks (flushers, auto-compaction) are tracked in a
  `JoinSet` and signalled through a `watch` channel, in-flight
  connections are joined within the grace deadline, and the declarative
  handler's flusher now holds only a `Weak` reference to its store —
  previously every handler built leaked one infinite orphan task.

## [1.4.0] - 2026-08-14

The configuration-honesty release: an invalid `config.toml` now surfaces
instead of silently booting on defaults, the configuration docs were audited
against what the code actually reads — and a meta-test keeps them honest —
and the last env-var family joins the `LT_` prefix. Around the code, the dev
tooling consolidates: cidx becomes the single CI source of truth and
probatum boots the real binary to check the wire contract. API surface
additive only (`FrontendEngine::update_asset_with_mime`,
`StaticAsset::set_mime_type`); no breaking change, no on-disk format change.

### Added

- **Canonical `LT_RAFT_*` env vars** (#190): the `[raft]` section was the
  last config family outside the `LT_` prefix convention. Each variable now
  reads `LT_RAFT_<X>` first and falls back to the legacy `LITHAIR_RAFT_<X>`
  alias — purely additive, `LT_RAFT_*` wins when both are set, and the
  legacy names stay accepted throughout 1.x.
- **Probatum black-box golden path** (#196): `probatum run` boots the real
  hello-world binary and asserts the wire contract of `/health`, `/ready`
  and `/info` over HTTP — what cargo tests can't see.
- **`task setup`** (#199): idempotent dev-environment bootstrap (rustup with
  the pinned toolchain, go-task, cidx, probatum, Docker check), callable
  directly via `scripts/setup.sh` when `task` itself is missing.

### Fixed

- **Invalid `config.toml` no longer silently ignored** (#188): the builder
  swallowed parse errors via `unwrap_or_default()`, silently starting on
  defaults — and a broken file also dropped every `LT_*` variable. The
  parse error is now surfaced (warning emitted once the log bridge exists),
  env vars are re-applied in the fallback, and unit tests pin both
  contracts: unparseable file errors, missing file stays silent defaults.
- **Extensionless clean URLs no longer download as `octet-stream`** (#197,
  closes #193): MIME detection derives the Content-Type from the path
  extension, so a clean URL like `/posts/hello` was served as
  `application/octet-stream` and browsers downloaded the page. New API:
  `FrontendEngine::update_asset_with_mime` and `StaticAsset::set_mime_type`
  let the caller declare the type explicitly (compression and cache TTL
  defaults recompute accordingly); extension-based detection is unchanged
  for all existing callers.

### Changed

- **CI single source of truth.** The Taskfile no longer duplicates pipeline
  definitions: `task ci` / `task pr` delegate to cidx (`cidx.toml` is the
  one place phases are defined), and a host-native `task check`
  (fmt + clippy `-D warnings`) covers the seconds-fast inner loop (#199).
- **Config docs/code parity, machine-enforced** (#189, #191): a full audit
  removed 34 documented env vars that no code reads and documented the 26
  env-only variables that were missing; a `no_orphan_features`-style
  meta-test now fails CI when a documented variable is unread or a read
  variable is undocumented — its first run already caught one drift
  (`LT_USE_SCC2`).
- **Pinned toolchain bumped to 1.97.1** to match the cidx CI image — the
  exact local/CI drift the pin exists to prevent (#195).
- **RUSTSEC-2026-0235 (rkyv 0.7) ignored with a guard** (#198): the
  vulnerable version enters `Cargo.lock` only as a never-enabled optional
  dependency of `rust_decimal`; the ignore is documented in
  `.cargo/audit.toml` and a `cargo tree` guard turns any future enablement
  into a red Security phase instead of a silent pass.
- **Golden path enforced end to end** (#183, #185, #186): the documented
  `lithair new` scaffold is now booted and exercised over HTTP by a BDD
  suite in the per-PR gate.

## [1.3.0] - 2026-07-08

The test-workflow release: the full per-PR pyramid now runs in CI, and the
week of resurrecting the dormant suites caught six real bugs — including a
data-loss one. Stable API surface unchanged (no additions, no removals; the
one removed env knob was undocumented and destroyed data). No on-disk
format change.

### Added

- **Compile-fail tests for the declarative macro surface** (trybuild, gate
  G2): typo'd attribute keys and — new — known attributes in the wrong
  position now fail the build with pinned diagnostics. Writing them exposed
  that `#[retention(...)]` on a *field* was silently ignored (a typo'd
  memory budget = production OOM, no error); the derive now validates
  attribute positions both ways (struct-only vs field-only). Example 07's
  aspirational struct-level `#[rbac(...)]` no-op is commented like its
  `#[sso]` neighbour.
- **`docs/TESTING.md`** — the test pyramid: tiers, who runs what, the
  new-feature/debug workflow, and the five rules distilled from the bugs
  the resurrected suites caught (#175, #176, #177).

### Changed

- **BDD coherence pass.** The realistic-model behavior suite (25 scenarios:
  user uniqueness, invoice `Decimal`-through-replay, >100KB documents under
  a retention byte budget) joins the per-PR CI gate via a dedicated serial
  runner. A new `no_orphan_features` meta-test walks `features/` and fails
  CI when a `.feature` file has no declared runner — unrun specs rot, and
  one hid a data-loss bug for months (#176). Deleted: 4 dead step modules
  (~880 lines testing imaginary APIs — Redis session stores, mock-era
  declarative steps) and 2 dead features (`basic`, `declarative_engine` —
  their live promises are covered by the model suite and the
  event-sourcing features).

### Removed

- **The `LT_MAX_LOG_FILE_SIZE` single-file log "rotation" — it destroyed
  event history.** Each rotation deleted the previous `.1` segment before
  renaming, so any history beyond ~2 segments was permanently lost; a
  restart replayed 1 item out of 50 in the reproduction. The knob was
  undocumented, env-only, and contradicted the event-sourcing promise
  (append-only log, hash chain, replay). Bounding file sizes is what the
  multi-file store (`LT_MULTI_FILE=1`, one append-only log per aggregate)
  and snapshot compaction are for — a new integration test pins replay +
  retention on that backend. Three never-wired BDD rotation steps went
  with it.

## [1.2.0] - 2026-07-04

Coherence and extensibility release: the legacy project name is fully retired,
the logging stack has one honest extension point, and the scaffold's
`LT_LOG_LEVEL` knob finally does what it says. Stable API surface: one
addition (`with_tracing_layer`); the removals are unstable-tier. No on-disk
format change.

### Changed

- **The legacy "Raftstone" name is fully retired.** The last code remnant, the
  low-level `engine::RaftstoneApplication` trait (unstable tier — renames
  allowed in a minor per [api-stability.md](docs/reference/api-stability.md)),
  is now **`engine::LithairApplication`**; docs and the stability table follow.
  The undocumented pre-1.0 env aliases `LT_COLT_ENABLED`/`LT_COLT_ORIGINS` are
  no longer read — use `LT_CORS_*`. (`RS_*` variables, the `RaftstoneModel`/
  `RaftstoneApi` derives and `RaftstoneLogger` were already gone.) Raft-the-
  algorithm names (`/_raft/*`, `.raftlog`, `RaftLeadershipState`) are NOT
  legacy branding and are unchanged — the on-disk names are frozen by the 1.x
  format promise anyway.

### Added

- **`with_tracing_layer(layer)`** — the log-provider extension point. A custom
  [`tracing_subscriber::Layer`] (rolling file, Loki, syslog, Sentry, test
  capture…) composes into Lithair's default subscriber at `serve()`; the
  global `RUST_LOG`/`LT_LOG_LEVEL` filter governs it like the built-in
  fmt/otel layers. First-wins semantics unchanged.

### Fixed

- **`LT_LOG_LEVEL` now actually works.** The scaffold's `.env` advertises it,
  config read it — but nothing ever applied it. It is now the filter fallback
  when `RUST_LOG` is unset (a set `RUST_LOG` still wins; neither set keeps the
  historical `error` fallback).

### Removed

- **Dead surface cut #3: the vestigial `logging` module** (~1,150 lines —
  `RaftstoneLogger`, destinations, rotation, formatter, its own
  `LoggingConfig`). A parallel logging stack that nothing in the framework
  ever called: the active pipeline has been the tracing subscriber
  (`log` bridge → `EnvFilter`/`RUST_LOG` → fmt/otel layers) since #107. It
  was exactly the decoy someone adding a log provider would mistake for the
  extension point. The real extension point (a builder hook for custom
  tracing layers) lands separately. `config::LoggingConfig` (the TOML/env
  surface) is unrelated and stays.

## [1.1.0] - 2026-07-03

Post-1.0 quality pass: internal reorganization for one-view readability, JSON
hardening on the write/admin paths, response/log hygiene, and a second dead-
surface cut. **The stable API surface is unchanged** — the removals below are
all outside the stable tier of
[`api-stability.md`](docs/reference/api-stability.md) (a minor, not a patch,
because the contract scopes unstable-item changes to minors). No on-disk
format change.

### Fixed

- **Cluster write path panic**: a valid-JSON non-object body (`42`, `"abc"`,
  `[..]`) panicked the request task via serde_json's `IndexMut`; malformed
  JSON silently became an empty entity. CREATE/UPDATE now require the body to
  parse as a JSON **object** (400 otherwise, with the parse error); DELETE is
  unconstrained (its body is unused).
- **JSON injection in error responses**: error bodies built with raw `format!`
  into JSON string literals (model-not-found, WAL/commit/apply errors, the
  user-controlled resync `target`) could emit malformed JSON or inject fields;
  all now build via `serde_json::json!` (safe escaping).
- Several 5xx error responses were sent **without a `Content-Type` header**;
  the response helpers now add it.

### Changed

- **`app/` split into per-brick files** (internal only, zero public-path
  change): the 7.5k-line `app/mod.rs` is now `mod.rs` (server lifecycle) +
  `replication.rs` + `data_admin.rs` + `frontend_admin.rs` +
  `model_dispatch.rs` + `tests.rs`. A new
  [code map](docs/architecture/code-map.md) gives the one-view brick ↔ module
  table (including the bricks that span modules) and the request-flow diagram.
- **HTTP responses consolidated on the `response::` helpers** (`json` /
  `json_value` / `json_serialize`): ~90 repeated
  `Response::builder()…expect(…)` blocks became one-liners; the single audited
  `expect` lives in `response.rs` where the invariant is provable. Admin JSON
  output switches pretty → compact (machine consumers unaffected).
- **Log-level policy** documented in
  [observability.md](docs/operations/observability.md): `info` is lifecycle-
  only (never per-request); per-write flow lines (cluster CRUD creation,
  consensus apply, replicated-item, audited-field traces) demoted to `debug`.
  Production at `RUST_LOG=info` is quiet and full-speed;
  `lithair_core=debug` turns the flow back on. Deliberately no compile-time
  level caps — operators keep runtime verbosity control.

### Removed

- **Dead surface cut #2** (over-engineering audit). Removed items with zero
  consumers, none in the stable tier of
  [`api-stability.md`](docs/reference/api-stability.md) (unstable/unlisted items
  may change in any minor): `serialization::bincode_optimized`
  (`SmartSerializer` & co., 374 lines, superseded by `serialization::binary` +
  the engine's direct bincode path); `http::ApiRouter`/`ApiRouterStats` (174
  lines, never wired); `rbac` `GoogleProvider` + the never-constructed
  `ProviderConfig::Google`/`OAuth`/`Ldap` variants (169 lines — OAuth2 support,
  if wanted, deserves a real implementation); `app::DeclarativeServe` (a compat
  shim for the retired `DeclarativeServer`, 115 lines); the private
  `lithair_core::macros` helper module. The `urlencoding` dependency moved to
  dev-dependencies (only a test used it) — consumers no longer pull it.

- **`#[derive(RaftstoneModel)]` removed from `lithair-macros`.** Its only
  output was `impl lithair_core::macros::GeneratedModel` — a **private** module
  path, so the derive could never compile for an external user (latently broken
  since the module was made private; zero users in or out of tree). Removal of
  already-broken behavior per the deprecation policy's accelerated clause.
  `#[derive(DeclarativeModel)]` is the supported derive.

- **`#[lithair_api]` removed from `lithair-macros`.** A pass-through no-op
  whose doc promised generated HTTP routes it never produced (route
  registration is `LithairServer::with_route()` at the call site); zero users.

- The crate-front doc example (docs.rs) now pins `lithair-core = "1.0"`
  (was `0.13`).

## [1.0.0] - 2026-06-30

**Lithair 1.0.** Promotes `1.0.0-rc.1` unchanged after a clean production soak
(no data loss; the upgrade path, secure-by-default admin and role-scoping were
exercised live).

All eight v1.0 roadmap gates are resolved: cluster operating envelope (G1),
macro parser hardening (G2), API-surface classification (G3), published
benchmarks (G4), real-world soak (G5), deprecation cycle exercised (G6), backup
proven (G7), frontend lifecycle API (G8).

**The stability contract is now in effect** ([`docs/reference/api-stability.md`](docs/reference/api-stability.md)):

- The **on-disk event-store format** is the strongest promise — any 1.x binary
  replays a store written by any earlier 1.x binary. No format change since 0.13.
- The **declarative surface** (annotations, the `LithairServer` builder, generated
  endpoints, operational + admin endpoints) and the **prelude** evolve additively
  within 1.x; removals go through the [deprecation policy](docs/policy/deprecation.md).
- Items classified *unstable* / `#[doc(hidden)]` are explicitly outside the promise.
- MSRV is the pinned toolchain, raised only in a minor with a CHANGELOG note.

Known boundary (not a regression): zero-downtime applies to content and frontend
reload; a binary/version change is a brief graceful restart — see
[upgrade.md → Downtime](docs/operations/upgrade.md#downtime-what-is-and-isnt-zero-restart).

No changes since `1.0.0-rc.1`.

## [1.0.0-rc.1] - 2026-06-28

First **1.0 release candidate.** All v1.0 roadmap gates are closed except the
real-world soak (G5), which this RC exists to perform: run it in production
through an upgrade cycle and report back before 1.0.0 final.

What 1.0 promises is now a contract, not an aspiration — see
[`docs/reference/api-stability.md`](docs/reference/api-stability.md) (stable /
unstable / hidden tiers + MSRV) and the [road to v1.0](docs/roadmap/v1.0.md).
Gates landed across 0.14–1.0.0-rc.1: cluster envelope (G1), macro parser
hardening (G2), API-surface classification (G3), published benchmarks (G4),
backup proven (G7), frontend lifecycle API (G8), and the deprecation cycle
exercised (G6). No on-disk format change since 0.13.

Since 0.16.0:

### Removed

- **Stale deprecations removed — deprecation cycle exercised** (gate G6). The
  `AdminHandler` trait and `dispatch_admin_route` (`http/admin.rs`), deprecated
  since **0.2.0** (`note = "Use ... ServerMetrics / handle_auto_admin_endpoints
  instead"`) and used by nothing, are removed — well past the policy's
  remove-no-earlier-than-N+2 window. This is the [deprecation
  policy](docs/policy/deprecation.md) proven end-to-end (deprecate → remove),
  the half that had never been demonstrated. (Other 0.2.0-deprecated items —
  `consensus::ConsensusConfig` / `DeclarativeConsensus` — stay: they're still
  load-bearing via `DeclarativeHttpHandler`, so their removal waits on a
  migration to `with_raft_cluster`.)

- **Dead surface cut** (over-engineering audit). Removed code with zero callers
  and no behavior: `engine::lockfree_engine` (a 373-line legacy engine
  superseded by `Scc2Engine`); the `Lithair<A>` low-level entry point + `run_app`
  + `LithairMode` (one mode, distributed commented out, used by no example —
  applications use `LithairServer`; the `RaftstoneApplication` trait stays, the
  engine uses it); `RouteGuard::RateLimit` (a stub that denied every request)
  and `RouteGuard::Custom` (which never invoked its closure — always `Allow`,
  a dead-flexibility no-op); and the unused `lazy_static` dependency. ~840 lines
  and one dependency gone, no functional change.

### Added

- **Benchmark harness + published baselines** (gate G4, issue #126).
  `task bench:baselines` (`benchmarks/run.sh`) drives the same `tools/loadgen`
  harness against Lithair and an Axum+SQLite baseline
  (`benchmarks/baseline-axum-sqlite`, file-backed for a durable-vs-durable write
  comparison), reporting CRUD throughput + p50/p95/p99.
  [`docs/performance/baselines.md`](docs/performance/baselines.md) publishes the
  methodology and an honest wins/loses: Lithair wins reads (~1.3–1.7 ms p50,
  flat under load), loses write throughput ~30–60× (single-leader durable
  append). Docs/scripts only — no library change. (Actix+Postgres, memory-growth,
  cold-start-replay and multi-run stddev are named as deferred in the doc.)

## [0.16.0] - 2026-06-22

Role-scoped admin access (issue #149). Builds on v0.15's secure-by-default
admin planes: an authenticated admin session was previously all-or-nothing —
now access can be tiered by role (content-manager / admin / super-admin), so
the people who update content don't need the keys to the whole server. No
on-disk format change; fully backward compatible (the scoping is opt-in).

### Added

- **Frontend management in the embedded admin UI** (issue #149, PR 3). The
  `/_data` dashboard (behind the `admin-ui` feature) gains a **Frontends** tab
  that wraps the `/_admin/frontend/*` API: lists each configured frontend with
  its kind/host, asset count, `sha256:` version and last-reload time, with a
  per-frontend reload button and a "reload all" button. No authorization logic
  in the page — the boundary is enforced server-side (a `403` shows an
  "insufficient role" message), and rendered values are HTML-escaped.

- **`with_admin_roles(frontend_roles, data_roles)`** — opt-in role scoping for
  the admin API planes (issue #149, PR 2). `with_data_admin()` alone still only
  requires authentication; with this, the frontend plane (`/_admin/frontend/*`)
  is restricted to `frontend_roles` and the data plane (`/_admin/data/*`) to
  `data_roles` (a session's role is read from `session.data["role"]`). This
  enables least-privilege tiers — e.g. a content-manager who can publish content
  and reload frontends but cannot touch the data/RBAC plane, vs admin vs
  super-admin. Backward compatible: existing `with_data_admin()` deployments are
  unchanged, and the gating is non-destructive of an explicit role scope
  regardless of builder call order.

- **`RouteGuard::RequireRole` is now implemented** (issue #149, PR 1). It was a
  stub that denied every request; it now resolves the live session (the same
  recognizer path #143 fixed) and checks the role at `session.data["role"]` —
  the convention the login examples establish via `session.set("role", …)` —
  against the allowed set. A matching role passes; a non-allowed role or no
  session gets `403` (authz fails closed). This is the primitive for
  role-scoped admin access (content-manager / admin / super-admin); the
  opt-in admin-plane gating and admin-UI page build on it.

## [0.15.0] - 2026-06-18

Production-readiness and v1.0-gate release. Makes an installed Lithair safe to
operate and extend by people other than the maintainer: the admin planes are
secure by default, `lithair new` produces a project that compiles, content can
be migrated in/out via the logical backup pair, and two more v1.0 gates close
(G2 macro hardening, G3 API-surface classification). No on-disk format change.

### Security

- **`with_data_admin()` is now secure by default** (issue #143). Enabling the
  data-admin / frontend-admin planes now auto-registers a `RequireAuth` guard
  over `/_admin/data/*` **and** `/_admin/frontend/*`, so a server configured
  with sessions/RBAC no longer exposes them unauthenticated (previously a guard
  was added only by `with_data_admin_ui()`, and `/_admin/frontend/*` — info
  disclosure + forced reload — had none, relying on the off-by-default
  firewall). Two supporting fixes: the route-guard `RequireAuth` path now
  recognizes the `Arc<SessionManager<…>>` shape produced by `with_sessions(...)`
  (it previously only matched a raw `PersistentSessionStore`, causing a
  `Failed to downcast session store` error with the documented API), and it now also checks session
  expiry. New `with_data_admin_public()` is the explicit, loudly-logged opt-out
  for dev/internal use (mirrors `with_data_admin_ui_public()`); with no session
  store configured the guard is a no-op, so single-user deployments are
  unaffected.

### Changed

- **Macro: unknown keys in model attributes are now a compile error**
  (gate G2, issue #128). The declarative attribute parsers previously
  **silently skipped** any key they didn't recognize — the class of bug that
  shipped three times (#75 `validate`, the `retention`/`pinned` miss, #122
  `db(fk)`). Now both the field-level attributes (`#[db]`, `#[http]`,
  `#[lifecycle]`, `#[permission]`, `#[rbac]`, `#[persistence]`, `#[relation]`)
  and the struct-level attributes (`#[server]`, `#[firewall]`, `#[retention]`,
  `#[schema]`) emit a `compile_error!` naming the offending key and listing the
  valid ones. Comma splitting in the value parsers is now quote-aware, so a
  rule value containing a comma stays whole instead of being torn (which would
  otherwise raise a spurious unknown-key error). This immediately surfaced and
  fixed a latent bug in the schema-migration example (`#[db(immutable)]`,
  silently dropped — `immutable` is a `#[lifecycle]` key, so the field was
  never actually immutable).

- **API surface classified for v1.0** (gate G3, issue #129). New
  [`docs/reference/api-stability.md`](docs/reference/api-stability.md) tiers
  every public item into stable / unstable / hidden and records the MSRV
  policy (minimum = the pinned toolchain, raised only in a minor with a
  CHANGELOG note). Engine internals public only for testability — `Scc2Engine`,
  `FileStorage`, `AsyncWriter`, the optimized persistence path — are now
  `#[doc(hidden)]` (no source-breaking change; they remain reachable but leave
  the documented surface). `EventStore` stays public, classified *unstable*
  (the `lithair verify` CLI opens it).

### Added

- **`lithair_core::prelude`** — the recommended one-line application import
  (`use lithair_core::prelude::*;`). Re-exports the stable user-facing
  surface: `LithairServer`, the derive/attribute macros, the custom-route
  types (`Method`, `RouteRequest`, `RouteResponse`, `StatusCode`,
  `response`), and the core RBAC types. This is the canonical stable v1.0
  application surface (gate G3 groundwork).

- **`POST /_admin/data/import`** (issue #37) — the symmetric counterpart of
  `POST /_admin/data/backup`: feed a logical backup back and it re-applies each
  record as an event, for content migration / seeding in one call. Accepts the
  full backup shape, a bare array of per-model exports, or a single
  `{model, data}` object. Idempotent by `id` (re-import overwrites, never
  duplicates) but appends events and restores current state, not history — the
  DR path remains the physical event-store copy. Partial failures (unknown
  model, non-array `data`) return `207 Multi-Status` with a per-model result
  set; as a write it is leader-routed in a cluster.

### Fixed

- **`lithair new` generated a project that did not compile.** The scaffold
  templates referenced `lithair_core::prelude::*` (which did not exist),
  pinned `lithair-core = "0.1"` (the current line is `0.14`), and emitted a
  custom-route handler written against an obsolete signature plus imports
  (`http`, `hyper`, `Full<Bytes>`) for crates the scaffold did not depend
  on. The templates now use the new prelude, pin `lithair-core` to this
  CLI's own version (`CARGO_PKG_VERSION`, so scaffolds track the release),
  carry only the dependencies they use, and emit a handler matching the
  current `with_route(RouteRequest) -> Result<RouteResponse>` contract. A
  new test (`scaffold_targets_current_version_and_api`) guards against this
  rot, and a freshly generated project was verified to compile end-to-end.

## [0.14.0] - 2026-06-16

This release closes the three "lifecycle of an installed product" gates on
the [road to v1.0](docs/roadmap/v1.0.md) — backup (G7), frontend updates
(G8), and cluster (G1, documented envelope) — so an operator can update
content, update the frontend, and trust backups without restarting Lithair
except on a binary change.

### Added

- **Frontend lifecycle admin API** (issue #134, PR #138). New
  `/_admin/frontend/*` endpoints (gated by `with_data_admin()`): `GET
  /_admin/frontend` lists every configured frontend with a comparable
  `sha256:` version; `GET /_admin/frontend/{key}` inspects one frontend's
  config, version and asset manifest; `POST /_admin/frontend/{key}/reload`
  reloads a single vhost (or `POST /_admin/frontend/reload` for all)
  atomically in memory. Reloads build the new asset set and swap it under a
  write lock, are node-local (correctly exempt from Raft write-redirection
  so a follower reloads its own assets), and touch neither the event store
  nor other vhosts. Covers both the path-prefix (`with_frontend_at`) and
  per-vhost (`with_vhost`) storage paths. The version is O(1) cached and
  recomputed only at load/reload. This turns "redeploy = restart everything"
  into "redeploy = one API call."

- **`lithair verify <data-dir>` CLI** (issue #133, PR #136). Opens an event
  store offline and runs the hash-chain verification an operator needs to
  check a restored backup by hand: exit `0` (valid), `1` (chain broken),
  `2` (could not open), with the full verification report on stdout.

- **Backup/restore end-to-end drill** (issue #133, PR #136).
  `backup_restore_drill_test.rs` backs up, wipes, restores to a fresh state,
  and asserts field-level identity, a valid hash chain, and a
  chain-continuing write after restore — in both JSON and binary log modes,
  plus the torn-tail case. A documented backup that has never been restored
  is a guess; this makes it a tested path.

### Fixed

- **On-disk format — binary log mode (`LT_ENABLE_BINARY`) is now usable**
  (PR #136). Proving the backup drill surfaced two latent bugs that made
  binary log mode non-functional in ≤0.13 (the default JSON mode was never
  affected):
  - The genesis event (whose `previous_hash` is `None`) was dropped on
    bincode replay because `EventEnvelope`'s hash fields used
    `skip_serializing_if`, which bincode encodes as an absent field rather
    than `None`. Removed `skip_serializing_if` (kept `serde(default)` so
    JSON stores written by earlier versions still read back unchanged).
  - Reopening a binary log failed because `EventStore::new` applied the
    JSON line reader to bincode frames: the `LT_ENABLE_BINARY` env var was
    merged into the struct field but not into the *initial* read path. Both
    the initial reads and the stored mode now use one resolved
    `effective_binary_mode`.

  Because binary mode could not produce a round-trippable store before
  v0.14, there is no functional pre-0.14 binary log to break; JSON-mode
  stores are byte-compatible. Operators relying on the on-disk format
  promise should note these are format-sensitive fixes.

### Docs

- **Cluster operations runbook + G1 envelope** (issue #104, PR #127). The
  cluster operating envelope (single-leader writes at a measured
  ~210–240 ops/s ceiling, static lowest-ID election, fixed membership) and
  its procedures are documented in `docs/operations/cluster.md`; G1 marked
  resolved (production-stable within that envelope).
- **v1.0 roadmap, deprecation policy, governance** (PR #125): `docs/roadmap/v1.0.md`
  (the three compatibility surfaces and the v1.0 gates), the
  deprecate-in-N / remove-in-N+2 [deprecation policy](docs/policy/deprecation.md),
  and `CODE_OF_CONDUCT.md`.
- Roadmap gates G7 (backup proven) and G8 (frontend lifecycle API) added
  and marked resolved (PRs #135/#137/#139).

## [0.13.0] - 2026-06-11

### Added

- **Graceful shutdown hook** (issue #112, PRs #114). New
  `LithairServer::serve_with_graceful_shutdown(shutdown: impl Future)`
  (also on the builder): the accept loop selects on the shutdown future
  (`biased` — a pending connection in the backlog can no longer win over
  a ready shutdown signal), the listening socket is closed before a 5s
  drain window for in-flight connections, then the call returns so the
  application can join its own background workers. `serve()` delegates
  with `std::future::pending()` — existing callers are byte-for-byte
  unchanged. Precise per-connection joins and internal-task draining are
  tracked in #115.

- **Tracing foundation** (issue #107 phase 1, PR #118). The default
  logger init is now a `tracing-subscriber` registry (an `EnvFilter`
  honoring `RUST_LOG`, same `error` fallback as the previous env_logger)
  plus a `tracing-log` bridge: all ~550 existing `log::*` call sites
  flow through unchanged, and a custom logger installed first (e.g.
  `RaftstoneLogger`) still wins — same try-semantics as before.
  Surgical spans on the critical paths: `http_request` (method, path,
  request_id), `event_append`, `snapshot_save`/`snapshot_load`,
  `retention_evict`, `event_replay`.

- **`X-Request-ID` correlation** (issue #107 phase 1, PR #118). Every
  response carries an `X-Request-ID` header: inbound values are honored
  when they are 1–128 bytes of visible ASCII (anything else is replaced
  — header-injection hygiene), otherwise a UUID v4 is minted. The id is
  recorded on the `http_request` span for log/trace correlation.

- **Opt-in OpenTelemetry OTLP exporter** (issue #107 phase 2, PR #119).
  New `otel` cargo feature (off by default — default builds are
  unchanged and compile none of it). With the feature and
  `LT_OTEL_ENDPOINT` set (e.g. `http://collector:4317`), spans export
  over OTLP/gRPC; `LT_OTEL_SERVICE_NAME` sets the resource name
  (default `lithair`). The batch exporter is flushed during graceful
  shutdown (bounded). Setting the env without the feature logs an
  explicit warning instead of failing silently. See
  `docs/operations/observability.md`.

- **Operations runbooks** (issue #106, PRs #110/#111/#113/#116/#117).
  `Dockerfile` + `docker-compose.yml` (bridge networking, named volume,
  non-root, healthcheck), systemd unit (`StateDirectory`, hardening) and
  Kubernetes manifests (single-replica + `Recreate` by design,
  startupProbe sized for event-store replay), plus four guides under
  `docs/operations/`: capacity planning (RAM/disk/CPU model incl. the
  retention-bounded formula), backup/restore/PITR (logical export vs
  physical event-store copy, torn-tail semantics for both JSON and
  binary log modes), and the version-upgrade playbook (additive vs
  breaking changes, `#[lithair_model]` requirement for `db(default)`
  compat, rollback window).

- **Production-realistic BDD coverage** (issue #105, PR #120). Four new
  models (`BddInvoice`, `BddDocument`, `BddUser`, `BddOrder`) exercise
  `rust_decimal` money, >100KB blobs under byte-budget retention,
  timezone-aware timestamps, serde enums, `Option` fields, nested
  structs and FK auto-join end-to-end — 25 scenarios. This coverage
  found both bugs fixed below.

- **Governance docs** (issue #108, PR #109): `CONTRIBUTING.md`
  (dev setup, `cidx run code` gate, trunk-based PR flow) and
  `SECURITY.md` (private disclosure via GitHub Security Advisories,
  supported-versions policy).

- **Example: configurable bind** (PR #110). `examples/01-hello-world`
  reads `HOST`/`PORT` from env (defaults unchanged: `127.0.0.1:8080`) —
  the pattern container deployments need.

### Fixed

- **`#[retention(max_mb = N)]` or `memory = "30d"` alone were silently
  ignored** (issue #121, PR #123). Both retention gates
  (`DeclarativeHttpHandler::new` and `Scc2Engine::enable_retention`)
  only activated the retention layer when a count was configured, so a
  budget-only or duration-only annotation capped nothing — a silent
  misconfiguration for v0.12 adopters. The gate predicate is now
  `RetentionConfig::is_configured()` (any of the three modes), defined
  in exactly one place and delegated to by `has_retention_limit()` and
  `RetentionLayer::is_active()`.

- **`#[db(fk = "table")]` was dropped by the macro parser** (issue
  #122, PR #124). `parse_db_attributes` walked TokenTrees one by one,
  so the pair-shaped `fk = "..."` never matched and `fk_collection` was
  `None` at runtime — the AutoJoiner could not expand the relation.
  Converted to the same string-level comma-split parsing as the issue
  #75 fix; flags and the `default = X` block are regression-pinned.
  Third silently-dropped-attribute bug in this parser — making unknown
  tokens a compile error is a candidate follow-up.

- **Warm-entry permission bypass through the public list seam**
  (PR #120 review). Extracting `list_response_json` from `handle_list`
  made it callable with explicit `user_perms` while the warm-entry gate
  only checked handler-configured extractors — a direct caller could
  get hot items permission-filtered but evicted pinned data appended
  unfiltered. Explicit perms now imply filtering is active.

### Changed

- `lithair-macros` bumped to 0.13 (the `#[db(fk)]` parser fix changes
  generated specs — every model deriving `DeclarativeModel` must be
  recompiled, which a `cargo update`/version bump does naturally).
- `env_logger` removed from `lithair-core` dependencies (replaced by
  the tracing stack; `RUST_LOG` behavior preserved, `RUST_LOG_STYLE`
  no longer honored — color follows tty detection).
- `.serena/` and `.cidx/` tool runtime state untracked (PR #103).

## [0.12.0] - 2026-05-29

### Added

- **`#[retention(memory = N)]` and `#[pinned]` annotations for memory/disk
  tiering** (issues #96, #97, #98). Lithair is memory-first but not
  memory-only. The new declarative annotations let a model declare how many
  items stay fully projected in RAM and which fields survive eviction:

  ```rust
  #[derive(DeclarativeModel)]
  #[retention(memory = 1000)]      // keep last 1000 items fully in memory
  pub struct Email {
      #[pinned] pub from: String,   // always in RAM, even after eviction
      #[pinned] pub subject: String,
      pub body: String,             // evicted with the rest; reloaded on demand
  }
  ```

  Three retention dimensions are supported and can be combined:

  - `memory = N` — count-based: cap on items fully in memory
  - `memory = "30d"` — duration-based: evict items older than the cutoff
    (s/m/h/d/w/y suffixes)
  - `max_mb = 512` — budget-based: evict oldest until total serialized
    hot-storage size ≤ budget

  Evicted items keep their pinned fields in a lightweight warm map for
  fast listing and filtering; non-pinned fields are reloaded from the event
  store on demand via reverse-scan with `aggregate_id` short-circuit (no
  full payload deserialization for mismatched events). The system stays
  100% event-sourced — no external DB, no separate CRUD paradigm.

- **Runtime retention overrides via environment variables**. Each
  dimension can be tuned at deploy time without recompiling:

  - `LT_<MODEL>_MEMORY_RETENTION=<count>`
  - `LT_<MODEL>_MEMORY_DURATION=<duration>` (e.g. `30d`)
  - `LT_<MODEL>_MEMORY_MAX_MB=<megabytes>`

  Model name is the last segment of `std::any::type_name::<T>()`,
  sanitized to alphanumeric + underscore and uppercased.

- **`/metrics` endpoint** for Prometheus-compatible monitoring, exposing
  per-model storage stats (item count, `.raftlog` size, snapshot size).

- **BDD coverage for the retention system**. New
  `cucumber-tests/features/persistence/retention.feature` with 22 core
  scenarios + step definitions in `cucumber-tests/src/features/steps/retention_steps.rs`.
  Three prioritized scenarios pass end-to-end via direct
  `DeclarativeHttpHandler` invocation (eviction-on-overflow, on-demand load
  from event store, env override wins over annotation).

### Fixed

- **Update of an evicted item no longer duplicates it** (PR #101 review,
  Gemini critical). When a PUT/PATCH/replication targets an item currently
  in the warm map, the warm entry is now cleared BEFORE the hot insert,
  preserving the exactly-one-place invariant. Previously the item briefly
  existed in both maps and `handle_list` emitted it twice.

- **`Scc2Engine::update_entry_volatile` no longer desyncs warm/hot under
  contention** (PR #101 review, CodeRabbit critical). `promote_from_warm`
  was called before `try_entry`, so a failed acquisition cleared the warm
  entry without registering anything in the hot map — silent data loss.
  The call now happens inside the success branches, paired with
  `maybe_evict`'s `track_insert` so the warm clear and hot registration
  are atomic from the caller's perspective.

- **`limit = 0` retention now correctly evicts the inserted item**
  (PR #96 review, CodeRabbit major). The previous `oldest == key`
  short-circuit kept exactly one item even at zero capacity.

- **Macro now declares `retention` and `pinned` as derive helper
  attributes** (PR #99 macro regression test). Without this, the
  compiler silently ignored both attributes on user models — the
  generated `RetentionAware::retention_config()` returned defaults
  regardless of what the user wrote.

### Changed

- `lithair-macros` bumped to 0.12 (helper-attribute declaration fix
  requires recompilation of every model deriving `DeclarativeModel`).

## [0.11.0] - 2026-05-24

### Fixed

- **SSE-over-HTTP now streams incrementally instead of buffering** (issue #93).
  The route dispatch infrastructure (`app/builder.rs` `with_handler` routes and
  `app/mod.rs` `handle_model_request`) previously converted every handler's
  `BoxBody` response into `Full<Bytes>` via `body.collect().await`, which
  fully buffered the response before sending it to hyper. For infinite SSE
  streams, this meant a JS `EventSource` subscriber on `/api/{model}/stream`
  received zero events until the connection closed. The `RouteResponse` type
  has been migrated from `Response<Full<Bytes>>` to
  `Response<BoxBody<Bytes, Infallible>>`, and the `body.collect()` calls have
  been removed. The SSE handler's `StreamBody` now passes through to hyper
  directly, delivering each event incrementally. Non-SSE consumers see
  identical behavior (their `Full<Bytes>` bodies are boxed transparently).

## [0.10.0] - 2026-05-23

### Added

- **`LithairServerBuilder::with_handler` now wires the builder-level SSE
  broadcaster onto the externally-constructed handler at `serve()` time**
  (issue #91). Pre-fix, only the `with_model` factory path called
  `set_sse_broadcaster` (`app/mod.rs:776`); handlers registered through
  `with_handler` started with no broadcaster regardless of whether
  `.with_sse(true)` was called on the builder. Net effect on the v0.9.0
  ergonomic path: the issue #89 fix (`apply_replicated_*` broadcasts) was
  a no-op for `with_model_ref`-registered models, and `GET /api/{model}/stream`
  returned `404 SSE not enabled`. The wiring now uses the same deferred-
  applier mechanism as the issue #86 session gate
  (`external_handler_sse_wirings`), so registration ordering between
  `with_handler` / `with_sse` is irrelevant. Same opt-in semantics:
  consumers who never call `.with_sse(true)` see byte-for-byte identical
  behavior to v0.9.1 — no broadcaster wired, `/stream` still 404s.

  Because `with_model_ref` delegates to `with_handler`, this also closes
  the LensMail Phase 4 gap end-to-end on the v0.9.0 documented path:

  ```rust
  let (builder, mail_handler) = LithairServer::new()
      .with_sse(true)
      .with_sessions(sm)
      .with_models_require_session(true)
      .with_model_ref::<Mail>("./data/mails", "/api/mails")
      .await?;
  // mail_handler.apply_replicated_item(...) now broadcasts on
  // /api/mails/stream as expected.
  ```

  Regression tests:
  `lithair-core/tests/issue_91_with_handler_sse_wiring_test.rs` — covers
  the wiring for `with_handler`, the same path via `with_model_ref`,
  the HTTP `/stream` route surface (no longer 404), and a backward-compat
  guard for SSE-off.

- **`DeclarativeHttpHandler::sse_broadcaster()`** — read-only accessor
  returning the installed `Arc<SseEventBroadcaster>` if any (`None` until
  wired). Useful for in-process consumers holding a programmatic handle
  (via `with_model_ref` or `with_handler`) that want to subscribe to the
  same per-model channel the framework's `/api/{model}/stream` route reads
  from, without going through HTTP.

### Changed

- **`DeclarativeHttpHandler<T>::sse_broadcaster` field** is now
  `OnceLock<Arc<SseEventBroadcaster>>` instead of
  `Option<Arc<SseEventBroadcaster>>` (issue #91 — interior mutability).
  Field is `pub(crate)`; only crate-internal call sites observe the type
  change. `with_sse_broadcaster(self, ...)` keeps the same public
  signature (returns `Self`) — only the internal storage primitive
  differs. First-call-wins semantics: subsequent installs silently no-op,
  matching the production lifecycle (one broadcaster per server,
  installed at `serve()` time, never replaced).

## [0.9.1] - 2026-05-23

### Fixed

- **`apply_replicated_item` / `apply_replicated_update` / `apply_replicated_delete`
  now broadcast SSE events** (issue #89). Pre-fix, the three programmatic /
  replicated apply methods on `DeclarativeHttpHandler<T>` updated storage
  and the event store but never called `broadcast_sse(...)` — so a
  subscriber on `/api/{model}/stream` only saw the initial `connected`
  event plus heartbeats, never the actual change events when writes came
  from the `with_model_ref` handle (added in v0.9.0) or from the cluster
  replication path. The methods now emit `"create"`, `"update"`, and
  `"delete"` respectively — the same operation names the HTTP CRUD path
  uses (`handle_create`, `handle_put`, `handle_delete`) so consumers can't
  tell write origin apart from the stream. The idempotent no-op branch
  in `apply_replicated_delete` (key not present) does NOT broadcast.

  Regression test: `lithair-core/tests/issue_89_replicated_sse_broadcast_test.rs`.

  Behavior is additive; no breaking API changes. Surfaced by the LensMail v2 IMAP
  sync worker which writes mails through `apply_replicated_item` from a
  background task and expected `/api/mails/stream` subscribers to see the
  inserts in real time.

### Added

- **`SseEventBroadcaster::subscribe(model_name)`** — public method
  returning a `tokio::sync::broadcast::Receiver<ModelChangeEvent>` for a
  given model channel. Used internally by the `/api/{model}/stream` SSE
  route and exposed publicly so consumers (and tests) can wire non-HTTP
  subscribers to the same channel. Channel capacity matches the
  existing route (1000 events; slow consumers receive `Lagged(n)` on
  `recv()`).

## [0.9.0] - 2026-05-21

### Added

- **`LithairServerBuilder::with_model_ref::<T>(data_path, base_path)`**
  (issue #85). A new builder method that registers a model for
  auto-generated CRUD **and** returns the `Arc<DeclarativeHttpHandler<T>>`
  to the caller, so background workers / OAuth callbacks / scheduled jobs
  can drive the model programmatically (via `apply_replicated_item`,
  `apply_replicated_update`, `apply_replicated_delete`) **without** giving
  up the session gate that `with_models_require_session(true)` provides.

  This is the missing "both at once" path between `with_model::<T>(...)`
  (gated CRUD, no handle) and `with_handler(arc, ...)` (handle, no
  auto-wired session store). Unlike `with_handler`, the builder
  constructs the handler internally, so the builder-level session store
  is wired onto the handler automatically — positive-path session
  validation (valid token → 200) works out of the box.

  The method is `async` (because `DeclarativeHttpHandler::new_with_replay`
  performs event-log replay I/O) and returns a tuple, so the chain
  breaks at this method:

  ```rust
  let (builder, mail_handler) = LithairServer::new()
      .with_sessions(session_manager)
      .with_models_require_session(true)
      .with_model_ref::<Mail>("./data/mails", "/api/mails")
      .await?;

  // mail_handler.apply_replicated_item(...).await — usable anywhere
  builder.serve().await?;
  ```

  Motivating use case: LensMail's Gmail OAuth + IMAP sync worker (see
  issue #85). Pre-#85, there was no API that gave both
  (1) session-gated auto-CRUD and (2) a programmatic handle for writes.

  Regression coverage: `lithair-core/tests/with_model_ref_test.rs` —
  4 tests covering programmatic write visibility through gated read,
  gate fires on unauthenticated read, programmatic writes do not
  bypass the read-side gate, and backward-compat with the flag off.

### Fixed

- **`with_handler` now respects `with_models_require_session(true)`** (issue
  #86, PR A of the #85/#86 pair). Pre-fix, switching a model registration
  from `with_model::<T>(...)` to `with_handler(handler, base_path)` to gain
  programmatic access to the handler silently bypassed the session gate
  even when the operator had explicitly opted into
  `with_models_require_session(true)`. Net effect was a security regression
  on the easiest "graduate to programmatic access" path:
  `GET /api/{model}` without an Authorization header returned 200 with the
  full collection instead of 401.

  Root cause: `with_handler` registered its CRUD routes via raw
  `with_route(...)` calls and never went through the `model_infos` pipeline
  in `LithairServer::serve()` where the `require_session` flag is applied.

  Fix: `with_handler` now records a deferred gate-applier closure with a
  cloned `Arc<DeclarativeHttpHandler<T>>`. At `serve()` time, after every
  builder method has run, the closures are invoked and flip the flag
  through interior mutability. To support this without breaking the Arc
  semantics that `with_handler`'s callers rely on,
  `DeclarativeHttpHandler::require_session` was changed from `bool` to
  `AtomicBool` and `set_require_session` now takes `&self` instead of
  `&mut self`. This is an internal change — public API is unchanged.

  Note: this fix does NOT auto-wire the builder-level session store onto
  the externally-constructed handler — that responsibility stays with the
  caller (call `handler.with_session_store(...)` before passing to
  `with_handler`). Without a session store, the gate fails closed (every
  request returns 401), which is the safe direction.

  Regression coverage: `lithair-core/tests/with_handler_session_gate_test.rs`
  pins the issue body's exact repro (`with_sessions` +
  `with_models_require_session(true)` + `with_handler` → 401 without auth)
  plus backward-compat (flag off → 200) and a POST gate test.

## [0.8.0] - 2026-05-19

### Fixed

- **Auto-compaction data-loss bug** (PR #84 follow-up, Gemini review).
  The initial #69 implementation called `EventStore::truncate_events()`
  from the server-side spawn loop without first writing a state
  snapshot — in an event-sourced system, the events ARE the state, so
  truncating without a snapshot means the next restart sees an empty
  log and reconstructs empty storage. Permanent data loss for any model
  that crossed its threshold. Three changes:

  - New `ModelHandler::compact()` trait method (default: no-op). The
    `DeclarativeModelHandler` impl delegates to a new
    `DeclarativeHttpHandler::compact()` that serializes the storage
    `HashMap` to JSON, writes it via `EventStore::save_snapshot`, then
    truncates the events log — atomically under the event-store write
    lock.
  - `DeclarativeHttpHandler::replay_events()` now loads any persisted
    snapshot before replaying events, so a restart after compaction
    reconstructs full state.
  - The server-side auto-compaction task in `LithairServer::serve()`
    now calls `handler.compact().await` instead of touching
    `truncate_events()` directly. `EventStore::truncate_events()`
    remains public but should never be called without a prior snapshot
    — the framework no longer does so internally.

  Also addressed in the same review:

  - `env_logger::try_init()` now runs **before** the auto-compaction
    spawn loop. Previously any `log::info!` emitted by the spawned
    tasks before the logger was initialized routed to the fallback.
  - The auto-compaction ticker now uses
    `MissedTickBehavior::Skip` (was the default `Burst`). Under load,
    missed check intervals no longer cause a burst of back-to-back
    compaction checks.

  Regression coverage: `lithair-core/tests/auto_compaction_test.rs`
  gains `compact_then_reopen_preserves_state` (writes 12 items,
  compacts, drops the handler, reopens against the same data dir,
  asserts all 12 items are visible) and
  `compact_then_append_then_reopen_replays_both` (snapshot + post-
  snapshot events are both replayed correctly).

### Added

- **Per-model storage and memory stats** (closes #72). Two new surfaces give
  operators a read-only view of each registered model's footprint, motivated
  by LensMail v2 capacity planning:

  - `GET /_admin/data/models/{name}/_stats` — JSON with `item_count`,
    `approx_ram_bytes`, `raftlog_size_bytes`, and two compaction fields
    currently returning `null` (gated on #69 wiring). 404 when the model
    name doesn't exist. Requires `with_data_admin()` like the sibling
    `/_admin/data/models/*` endpoints.
  - `GET /metrics` — extended with three new Prometheus gauges per
    registered model: `lithair_model_items{model="..."}`,
    `lithair_model_ram_bytes{model="..."}`,
    `lithair_model_raftlog_bytes{model="..."}`.

  `approx_ram_bytes` is a sample-based estimate (up to 16 items
  JSON-serialized, averaged, multiplied by live count) — useful for order-
  of-magnitude capacity planning, not billing. See `ModelStats` docs for
  the methodology and biases. Custom `ModelHandler` impls can override
  `get_stats` with a cheaper sizing primitive if they have one.

- **Builder-driven auto-compaction of `.raftlog`** (closes #69). New opt-in
  `LithairServerBuilder` flag that periodically truncates each registered
  model's event log when its event count crosses a configurable threshold.
  Motivated by LensMail v2: every full-snapshot mutation (e.g. mark-as-read
  toggles) appends a full object dump to `.raftlog`, accumulating storage
  consumers had to manage with their own cron + monitoring loop.

  ```rust
  use std::time::Duration;
  LithairServer::new()
      .with_model::<Mail>("./data/mails", "/api/mails")
      .with_auto_compaction(10_000, Duration::from_secs(300))
      .serve()
      .await?;
  ```

  Behind the scenes, `serve()` spawns one tokio task per registered model
  that periodically checks the event count and calls the new
  `ModelHandler::compact()` method. This method is responsible for
  atomically creating a state snapshot before truncating the event log,
  preventing data loss. The underlying compaction primitives in
  `SnapshotStore` and `EventStore` are unchanged — this is a thin opt-in
  driver on top. Lifecycle matches the existing background-flusher pattern
  (`DeclarativeHttpHandler::new`): spawned and forgotten, aborted on
  runtime shutdown.

  New public API: `engine::AutoCompactionConfig`, constants
  `DEFAULT_AUTO_COMPACTION_CHECK_INTERVAL`, `DEFAULT_SNAPSHOT_THRESHOLD`
  (re-exported from `engine::snapshot`), and `ModelHandler::event_store_arc()`
  trait method (default impl returns `None`; `DeclarativeModelHandler`
  returns the underlying store). Default is **disabled** — calling
  `with_auto_compaction(...)` (or `with_auto_compaction_config(...)`) opts
  in; not calling it preserves current behavior for every existing consumer.

  A threshold of `0` is rejected at builder time —
  `with_auto_compaction(0, ...)` panics, and `AutoCompactionConfig::new`
  returns `None`. Custom `ModelHandler` impls that don't back themselves
  with an `EventStore` are silently skipped (the trait method's `None`
  default).

## [0.7.1] - 2026-05-17

### Fixed

- **Double-Arc footgun in `with_models_require_session(true)`** (closes #80).
  Surfaced by LensMail hours after v0.7.0 published. When a consumer wrote
  the obvious `SessionManager::new(Arc::new(store))`, the compiler accepted
  it (because `impl SessionStore for Arc<T>` is a blanket), producing a
  `SessionManager<Arc<PersistentSessionStore>>` whose stored shape didn't
  match either `Arc` variant tried by `has_valid_session`. The gate
  silently rejected 100% of authenticated requests with HTTP 401 — even
  ones with valid tokens that `/auth/me` accepted. Two-part fix (PR #81):

  - **A — split `SessionManager` constructor.** `new(S)` keeps its
    by-value semantics; new `from_arc(Arc<S>)` is the explicit "I already
    have an Arc" path. Same split for `with_config` / `from_arc_with_config`.
    Consumer code that previously wrote `SessionManager::new(arc_store)`
    should switch to `SessionManager::from_arc(arc_store)`.
  - **B — fail-fast at boot.** `LithairServer::serve()` now does a
    one-time downcast of the registered session store when
    `models_require_session = true && any simple-CRUD model is registered`.
    If the shape is unrecognized — or if the flag is on with no store
    registered at all — `serve()` returns an error with a diagnostic
    naming the actual `TypeId` and pointing at `from_arc`, instead of
    silently 401-ing every request.

  Defense-in-depth: A makes the bad shape construction explicit (and
  the new doc-comments reference #80 directly), B catches anything that
  still slips through (e.g., a future store type added without updating
  the downcast).

- **Example `examples/06-auth-sessions` was carrying the buggy pattern.**
  Switched from `SessionManager::new(arc_store)` to
  `SessionManager::from_arc(arc_store)` with an explanatory comment.
  LensMail likely learned the bad pattern from this example — fixing the
  example removes the pedagogical regression vector.

### Changed (internal, no API change)

- New `pub(crate) RecognizedSessionStore` enum (`lithair-core/src/session/mod.rs`)
  centralizes the set of session-store shapes the framework recognizes.
  Used by both the gate's runtime check (`has_valid_session`) and the
  boot-time fail-fast in `serve()`. Single source of truth — adding a
  new shape requires one edit, not two. Suggested by CodeRabbit review
  on #79, applied as a follow-up commit on #81.

## [0.7.0] - 2026-05-17

### Added

- **`LithairServer::with_models_require_session(bool)`** — new builder method
  that gates all auto-generated `/api/{model}` endpoints. When set to `true`,
  any request without a valid active session is rejected with **HTTP 401**.
  Default is `false` (fully backward-compatible). Closes #78 (consumer-driven
  request from LensMail).

  ```rust
  LithairServer::new()
      .with_sessions(SessionManager::new(store))
      .with_models_require_session(true)   // ← new
      .with_model::<Account>("./data/accounts", "/api/accounts")
      .serve()
      .await?;
  ```

  Targets the binary "session required" policy without the ceremony of full
  RBAC (`with_model_full` + per-field `#[permission]` annotations). The flag
  intentionally exempts `with_model_full` registrations — they already have
  RBAC and don't need this. Session lookup handles both `Bearer <token>`
  headers (case-insensitive) and `session_token=` cookies; `OPTIONS`
  preflight requests are exempted.

- **`lithair_macros::__private` module** with `#[doc(hidden)] pub use` for
  `serde_json`, `clap`, `tokio`, `anyhow`. Consumers using `#[derive(DeclarativeModel)]`
  no longer need to declare these as direct dependencies in their own
  `Cargo.toml`. Closes #66.

### Fixed

- **`#[http(validate = "non_empty")]` and other field validators are now
  enforced on POST.** Closes #75. Root cause was a macro parser bug:
  `parse_http_attributes` walked `tokens.into_iter()` `TokenTree` by
  `TokenTree`, matching on the `validate` `Ident` alone — `extract_string_value`
  then returned `None` because the single token had no quotes, so
  `attrs.validation` stayed empty for every field and the generated
  `HttpExposable::validate()` body was effectively a no-op. Fixed by
  rewriting `parse_http_attributes` to use `tokens.to_string() + split(',')`,
  matching the pattern already used by `parse_firewall_attributes`,
  `parse_model_http_attributes`, and `parse_server_attributes` in the same
  file (PR #76). `#[db(unique)]` was unaffected (single-token, no key=value
  to reassemble) — which is why uniqueness worked while validators didn't.
  7 behavior tests + 1 token-level regression test added.

- **`with_sessions(...)` + `with_model::<T>(...)` now actually threads the
  session store into the auto-generated handler.** Pre-existing latent gap:
  only `with_model_full` propagated the session store via
  `set_session_store_any`; the plain `with_model` path produced a handler
  with `session_store: None`. Surfaced and fixed while implementing #78.

- **Session-store downcast accepts both shapes.** Pre-existing
  `extract_role_from_request` only downcast to `Arc<PersistentSessionStore>`,
  but `with_sessions(...)` stores `Arc<SessionManager<S>>`. RBAC was
  silently broken for `with_sessions` users. The new `has_valid_session`
  helper accepts both shapes (PR #79 bonus fix).

### Documentation

- README: `Distributed consensus` now states it's opt-in via the `cluster`
  feature; single-node deployments don't pay for it (PR #74).
- README: `/observe/metrics` reframed as planned — the route is not yet
  registered, only placeholder utilities exist (PR #74).

### CI / Infrastructure

- `.github/workflows/cidx.yml` regenerated with Node 24-compatible action
  versions (`actions/checkout@v6`, `actions/setup-go@v6`,
  `actions/upload-artifact@v7`, `actions/download-artifact@v8`,
  `go-version: 1.26`). Closes downstream impact of cidx-org/cidx#138.
  Resolves GitHub's Node 20 deprecation deadline (2026-06-02).

## [0.6.1] - 2026-05-13

### Security

- Resolved 11 transitive `cargo-audit` advisories surfaced by `cidx run
  security` (closes #54). All fixed via `cargo update`; no direct-dep
  Cargo.toml changes required:
  - `aws-lc-sys` 0.35.0 → 0.41.0 — RUSTSEC-2026-0044/0045/0046/0047/0048
  - `bytes` 1.11.0 → 1.11.1 — RUSTSEC-2026-0007
  - `quinn-proto` 0.11.13 → 0.11.14 — RUSTSEC-2026-0037
  - `rustls-webpki` 0.103.8 → 0.103.13 — RUSTSEC-2026-0049/0098/0099/0104
- Added `.gitleaks.toml` with an allowlist for `jwt_token_*_authenticated`
  documentation placeholders in API examples (10 false positives, all in
  `docs/guides/crud-integration.md` and `docs/reference/api-reference.md`).
- Re-enabled the `security` phase in the cidx CI pipeline (`cidx.toml` and
  regenerated `.github/workflows/cidx.yml`). Two transitive unmaintained
  warnings remain (`bincode` 2.x and `rustls-pemfile` 2.x) with no
  published replacement — kept visible in `cargo audit` output without
  blocking CI.

## [0.6.0] - 2026-05-12

### Added

- `lithair_core::app::request` module with body-reading helpers for custom
  routes (#63):
  - `read_body(req) -> Result<Vec<u8>>` — drain request body into bytes
  - `read_body_with_limit(req, max_bytes) -> Result<Vec<u8>>` — bounded read
    with a `Content-Length` pre-check plus a streaming `http_body_util::Limited`
    enforcement that aborts the read as soon as the cap is exceeded (closes
    the DoS path on chunked / unknown-length bodies — flagged by Gemini)
  - `read_body_as_string(req) -> Result<String>` — drain + UTF-8 decode
  - `read_body_json::<T>(req) -> Result<T>` — drain + `serde_json::from_slice`

  Closes the last consumer-side leak below the Lithair abstraction (after
  #59 closed handler signatures and #61 closed the response builder).
  Consumers like kovre serving `PUT /api/config` no longer need to re-add
  `http-body-util` and `bytes` as direct dependencies just to call
  `BodyExt::collect()` and walk the resulting `Bytes`.

## [0.5.0] - 2026-05-12

### Added

- `response::builder()` — chained `ResponseBuilder` returning `RouteResponse`,
  supporting `.status()`, `.header()`, `.body()`, and `.json_value()`. Lets
  consumers (e.g. kovre serving static assets with `Cache-Control: immutable`)
  drop direct `bytes` / `http-body-util` / `hyper` deps for the custom-header
  case that `response::json` / `text` / `html` can't cover (those hard-code
  `Content-Type` and nothing else). `body(...)` accepts anything
  `Into<Bytes>` — `&'static str`, `String`, `Vec<u8>`, `Bytes` — so the same
  shape covers static-asset and dynamic-payload callers (#61).
- `LithairServerBuilder::with_not_found_handler_async` — async-closure variant
  of `with_not_found_handler` that applies `Box::pin` internally. Mirrors
  `with_route_async` (v0.4.0) for symmetry; the existing sync-pinned variant
  remains for handlers that need explicit pinning control (#61).

## [0.4.0] - 2026-05-12

### Added

- `RouteRequest` and `RouteResponse` type aliases in `lithair_core::app` for
  consumer ergonomics. Custom-route consumers can now drop direct deps on
  `bytes`, `http`, `http-body-util`, and `hyper` from their `Cargo.toml` when
  they only need to type the handler signature — the four crates remain
  transitive deps of `lithair-core`, but no longer have to be tracked in
  lock-step by every downstream `Cargo.toml`. `http::Method` and
  `http::StatusCode` are also re-exported from `lithair_core::app` for the
  same reason (#59).
- `LithairServerBuilder::with_route_async` — convenience builder that accepts an
  async-closure handler and applies `Box::pin` internally. Mirrors the common
  `|req| async move { ... }` ergonomic while leaving the existing
  `with_route` (manual `Pin<Box<dyn Future<...>>>`) available for handlers
  that need explicit pinning control or that compose pre-built futures (#59).

## [0.3.0] - 2026-05-12

### Added

- `response::json_value(status, &serde_json::Value)` for typed JSON
  responses without `.to_string()` boilerplate (#47).
- `response::json_serialize<T: Serialize>(status, &T)` for typed JSON
  responses serialized directly from a `Serialize` value (#47).
- `query::param(query, key)` for single-key extraction from a query
  string, percent-decoded, bypassing the filter-spec semantics of
  `parse_query_params` (#48). Values like `>foo` are returned as the
  literal string instead of being parsed as a `Gt` filter. First
  occurrence wins on duplicate keys; empty decoded values map to `None`.

### Fixed

- **BDD cluster test isolation** (#29): Raft WAL/snapshot paths were hard-coded
  to `./data/raft/node_{N}/...` and ignored the test harness's
  `EXPERIMENT_DATA_BASE` tempdir, causing stale entry replay across runs and
  apparent leader connection drops (real cause: leader hang on apply-wait-loop
  for phantom entry indices). New `raft_base_dir()` helper resolves
  `LITHAIR_DATA_DIR` > `EXPERIMENT_DATA_BASE` > `./data`. Closed 4/11 → 11/11
  on `real_cluster_test.feature`.
- **`HttpServer::serve()` panic on std::thread workers** (#52): worker threads
  called `Handle::current()` from a `std::thread::spawn` context — panics
  silently, clients see `Empty reply from server`. Latent since the initial
  threaded-server implementation; surfaced only on in-process mock cluster
  paths. `serve()` now owns an explicit `tokio::Handle` (reuse from caller or
  build dedicated multi-thread); per-connection workers use it directly.
  Closed 0/14 → 14/14 on `distribution_clustering.feature`.
- **HTTP 404 status on successful static file responses** (#56): static-file
  dispatch gated on `method == GET`, so HEAD requests (used by `curl -I`,
  SEO bots, and monitoring probes) fell through to the default 404 JSON
  handler — body was correct on GET so browsers never noticed, but headers
  lied for HEAD. Static dispatch now accepts both GET and HEAD; HEAD emits
  `Content-Length` and an empty body per HTTP spec.
- `detect_mime_type` extended for `.xml`, `.rss`, `.atom`, `.woff2`,
  `.webmanifest`, `.ico`, `.wasm`, `.pdf`, `.webp`, `.txt`, `.md` (#56) —
  `/rss.xml` was previously served as `application/octet-stream`.

### Infrastructure

- Switched CI to [cidx](https://github.com/cidx-org/cidx) v1.7.0 (#53). The
  workflow `.github/workflows/cidx.yml` replaces the legacy `ci.yml` +
  `ci-fast.yml`. Developers and sub-agents can now run `cidx run code` (~6s)
  locally instead of waiting on GitHub Actions wall-clock time.
- BDD test harness now captures spawned-node stderr/stdout to a deterministic
  temp dir, and the cluster startup probe replaces a 500 ms sleep with an
  active `/health` poll (named-and-causal error message on timeout). Surfaces
  the next cluster-layer regression in seconds rather than minutes.

## [0.1.4] - 2026-04-29

### Added

- `LithairServer::with_vhost(host, builder)` and `with_default_vhost(builder)`
  — host-header-based routing primitive enabling multi-site hosting from a
  single binary without an external proxy (#30, #31). O(1) lookup, 23 tests.
- `LithairServer::with_redirect(from_host, to_host, ...)` — built-in 301
  redirect primitive (#36). Preserves path + query, applies to all HTTP
  methods, self-redirect-loop guard included.
- Blog post: ["The Layer I Stopped Choosing"](https://arcker.org/blog/2026-04-24-lithair-vhost-routing/).

### Fixed

- Clippy 1.95 compatibility fixes across macros and examples.
- `host_id` collision fix in the SCC2 store (per-vhost SCC2 derivation now
  collision-free).
- `LithairServer` no longer leaks host-agnostic frontends into a matched
  empty vhost.

## [0.2.0] - 2026-05-05

### Removed (breaking)

- `lithair_core::http::DeclarativeServer<T>` — the legacy single-model
  Hyper-direct server is gone. Use `LithairServer::new()` with
  `.with_port(...)`, `.with_declarative_model::<T>(path, base_path)`,
  and `.serve()` instead. Tracking: #42 (phase 4 + 5).
- `lithair_core::http::{GzipConfig, ObserveConfig, PerfEndpointsConfig,
  ReadinessConfig, RoutePolicy}` — these helper config types were defined
  alongside `DeclarativeServer` and only used through it. They were not
  referenced by any in-tree consumer outside `declarative_server.rs`.
- `lithair_core::http::DeclarativeServe` re-export — the `DeclarativeServe`
  convenience trait (`MyModel::serve_on_port(port).await?`) survives at
  its new public path **`lithair_core::app::DeclarativeServe`**. Default
  impls now delegate to `LithairServer` (behavior-preserving). The trait
  bound now also requires `HasSchemaSpec`; every type produced by
  `#[derive(DeclarativeModel)]` already implements it, so in-tree macro
  users are unaffected.

### Changed

- Macro-generated `main()` (single-node and distributed variants of
  `#[server(main, ...)]`) builds on `LithairServer` end-to-end —
  no remaining reference to `DeclarativeServer` in emitted code.

### Added

- `LithairServer` now serves built-in `/health`, `/ready`, `/info` ops
  endpoints out of the box (#40, #41) — previously only `DeclarativeServer`
  did. User-registered `.with_route()` overrides take precedence.

## [0.1.3] - 2026-04-01

### Added

- **Cluster Hardening**
  - Leader heartbeat (empty AppendEntries every election_timeout/3) to prevent unnecessary elections
  - WAL replay on startup — restores ConsensusLog state from disk after node restart
  - WAL compaction after snapshot — crash-safe (write to temp file, atomic rename)
  - Corruption guard in WAL reader (max 256MB per entry, graceful stop on bad data)
  - Conservative WAL replay: entries restored but not marked committed (cluster re-establishes consensus)
  - Per-follower match_index tracking in background catch-up task
  - 20 new cluster unit tests covering concurrency, corruption, edge cases

- **Write Path Optimization**
  - Write path sends single entry to followers instead of full log history (O(1) vs O(n))
  - Commit notifications send commit index only, background task handles lagging followers

- **HTTP & API**
  - PATCH endpoint for partial JSON merge updates
  - `#[db(unique)]` constraint enforcement on create, update, and patch
  - `#[lifecycle(immutable)]` field enforcement on update
  - `#[http(base_path = "custom")]` to override auto-generated REST path
  - `#[schema(version = N)]` for configurable schema version
  - Compile-time field validation in DeclarativeModel
  - 409 Conflict responses for unique constraint violations
  - PATCH added to CORS allowed methods + OPTIONS preflight handling
  - Audited field change logging on update and patch
  - URL percent-decoding for query filters and path IDs
  - OpenAPI 3.1 auto-generation from DeclarativeModel (#10)
  - SSE real-time subscriptions for model changes (#12)
  - Query, filter, and pagination on collection endpoints (#11)
  - System metrics module: CPU, RAM, load, RSS, request stats (#13)
  - In-memory AccessLogBuffer for zero-spawn log reads (#8)
  - TestHandler for integration testing DeclarativeModels

- **Infrastructure**
  - Feature-gate TLS, MFA, and cluster dependencies (#20)
  - Access logging for LithairServer (#6)
  - Real client IP in access logs behind reverse proxy (#7)
  - Pre-Merge Checklist added to CLAUDE.md

### Changed

- Renamed cluster binaries: `pure_declarative_node` → `lithair-cluster-node`, `blog_replicated_node` → `blog-cluster-node`
- Data directories renamed: `pure_node_{id}` → `node_{id}`
- Deprecated `DeclarativeConsensus`, `ConsensusConfig`, `HyperReplicationCoordinator` in favor of `LithairServer::with_raft_cluster()`
- BDD Taskfile tasks aligned with actual feature file locations

### Removed

- 3 dead cluster modules: `raft_replication.rs`, `optimized_replication.rs`, `simple_replication.rs` (-1310 lines)
- Dead modules and unused dependencies (-4185 lines, #19)
- Legacy code, old prelude, obsolete tools (#17)

### Fixed

- Firewall middleware configuration in LithairServer (#18)
- BDD test references to nonexistent binary names and paths
- Heartbeat and commit notifications now include correct `prev_log_index`/`prev_log_term`
- WAL corruption test writing to wrong file path
- Duplicate `node_{id}` path in stress test event directory construction

## [0.1.1] - 2025-02-07

### Added

- `lithair new` scaffolding CLI with BDD tests
- Native TLS termination with certificate fingerprint logging (#5)
- LithairServer hardening for self-sufficient deployment
- Custom handler DX improvements: error wrapping, 404 handler, response helpers
- Frontend framework integration examples (React, Angular, Vue, Svelte, Astro)
- Trunk-based development workflow documentation (#4)

### Changed

- Migrated `RS_*` env vars to `LT_*` prefix (#3)
- Reorganized examples with numbered progression (01-hello-world through 11-frontend-integrations)

### Fixed

- Security hardening: fail-closed guards, symlink safety, stale asset cleanup
- Eliminated risky `unwrap()`, fixed doc warnings, removed dead `println!()`
- All clippy warnings resolved across workspace
- CI pipeline optimizations (Alpine builds, disk space, release profiles)

## [0.1.0] - 2025-01-20

### Added

- **Core Framework**
  - Declarative model pattern with `#[derive(DeclarativeModel)]` macro
  - Memory-first architecture with SCC2 lock-free concurrent engine
  - Event sourcing with Write-Ahead Log (WAL) for durability
  - Hyper-based HTTP server with automatic REST API generation

- **Security**
  - Role-Based Access Control (RBAC) with field-level permissions
  - Session management with state engine
  - JWT authentication support
  - Input validation and security hardening

- **Clustering**
  - OpenRaft integration for distributed consensus
  - Automatic node discovery and leader election
  - Data replication across cluster nodes

- **Schema Management**
  - Auto-generated database schema from declarative models
  - Manual migration mode with approval workflow
  - Disk persistence for schema changes

- **Developer Experience**
  - Comprehensive mdBook documentation
  - Production-ready examples (SCC2 server, Raft replication, RBAC SSO)
  - BDD testing with Cucumber
  - Taskfile-based build system

### Dependencies

- Upgraded reqwest from 0.12 to 0.13

[Unreleased]: https://github.com/lithair/lithair/compare/v1.11.1...HEAD
[1.11.1]: https://github.com/lithair/lithair/compare/v1.11.0...v1.11.1
[1.11.0]: https://github.com/lithair/lithair/compare/v1.10.0...v1.11.0
[1.10.0]: https://github.com/lithair/lithair/compare/v1.9.0...v1.10.0
[1.9.0]: https://github.com/lithair/lithair/compare/v1.8.0...v1.9.0
[1.8.0]: https://github.com/lithair/lithair/compare/v1.7.0...v1.8.0
[1.7.0]: https://github.com/lithair/lithair/compare/v1.6.0...v1.7.0
[1.6.0]: https://github.com/lithair/lithair/compare/v1.5.0...v1.6.0
[1.5.0]: https://github.com/lithair/lithair/compare/v1.4.0...v1.5.0
[1.4.0]: https://github.com/lithair/lithair/compare/v1.3.0...v1.4.0
[1.3.0]: https://github.com/lithair/lithair/compare/v1.2.0...v1.3.0
[1.2.0]: https://github.com/lithair/lithair/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/lithair/lithair/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/lithair/lithair/compare/v1.0.0-rc.1...v1.0.0
[1.0.0-rc.1]: https://github.com/lithair/lithair/compare/v0.16.0...v1.0.0-rc.1
[0.16.0]: https://github.com/lithair/lithair/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/lithair/lithair/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/lithair/lithair/compare/v0.13.0...v0.14.0
[0.1.3]: https://github.com/lithair/lithair/compare/v0.1.1...v0.1.3
[0.1.1]: https://github.com/lithair/lithair/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/lithair/lithair/releases/tag/v0.1.0
