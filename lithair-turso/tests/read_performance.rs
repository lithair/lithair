//! Regression tests and profiling harness for lithair/lithair#323:
//! prepared statements, page cache retention, concurrent `Commands::read`,
//! and `View::get_many`.
use lithair_turso::{Database, Decision, Error, Write};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

fn read_proc_io() -> (u64, u64) {
    let Ok(text) = std::fs::read_to_string("/proc/self/io") else {
        return (0, 0);
    };
    let mut rchar = 0;
    let mut syscr = 0;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("rchar:") {
            rchar = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("syscr:") {
            syscr = v.trim().parse().unwrap_or(0);
        }
    }
    (syscr, rchar)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn commands_read_runs_concurrently_without_blocking_on_write_lock() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::open(tmp.path().join("concurrent.db").to_str().unwrap())
        .await
        .unwrap();
    let commands = db.commands("tenant-a", &["docs"]).unwrap();

    commands
        .execute(|_| {
            Box::pin(async {
                Ok(Decision::Commit {
                    writes: vec![Write::put("docs", "k1", json!({"v": 1}))],
                    reply: Value::Null,
                })
            })
        })
        .await
        .unwrap();

    // Hold the single writer connection inside a `BEGIN IMMEDIATE` transaction.
    let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let writer = {
        let commands = commands.clone();
        tokio::spawn(async move {
            commands
                .execute(move |_| {
                    Box::pin(async move {
                        entered_tx.send(()).unwrap();
                        let _ = release_rx.await;
                        Ok(Decision::Commit {
                            writes: vec![Write::put("docs", "k1", json!({"v": 2}))],
                            reply: json!(2),
                        })
                    })
                })
                .await
        })
    };
    entered_rx.await.unwrap();

    // Multiple concurrent `Commands::read` calls must finish while the writer
    // still holds the write lock, each observing the committed snapshot (v=1).
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..6 {
        let commands = commands.clone();
        set.spawn(async move {
            commands
                .read(|view| {
                    Box::pin(async move {
                        let doc = view.get("docs", "k1").await?;
                        Ok(doc)
                    })
                })
                .await
        });
    }
    let reads = tokio::time::timeout(Duration::from_secs(5), async {
        let mut results = Vec::new();
        while let Some(res) = set.join_next().await {
            results.push(res.unwrap().unwrap());
        }
        results
    })
    .await
    .expect("concurrent reads must not block behind a held write transaction");
    assert_eq!(reads.len(), 6);
    for doc in reads {
        assert_eq!(doc, Some(json!({"v": 1})));
    }

    // Release the writer and verify subsequent reads immediately observe v=2.
    release_tx.send(()).unwrap();
    assert_eq!(writer.await.unwrap().unwrap(), json!(2));

    let after = commands
        .read(|view| Box::pin(async move { Ok(view.get("docs", "k1").await?) }))
        .await
        .unwrap();
    assert_eq!(after, Some(json!({"v": 2})));
}

#[tokio::test]
async fn commands_read_catches_errors_and_panics_and_keeps_pool_healthy() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::open(tmp.path().join("panics.db").to_str().unwrap()).await.unwrap();
    let commands = db.commands("tenant-a", &["docs"]).unwrap();

    commands
        .execute(|_| {
            Box::pin(async {
                Ok(Decision::Commit {
                    writes: vec![Write::put("docs", "ok", json!({"alive": true}))],
                    reply: Value::Null,
                })
            })
        })
        .await
        .unwrap();

    let err = commands.read::<(), _>(|_| Box::pin(async { anyhow::bail!("denied") })).await;
    assert!(matches!(err, Err(Error::Command(_))));

    let sync_panic = commands.read::<(), _>(|_| panic!("sync read panic")).await;
    assert!(matches!(sync_panic, Err(Error::Command(_))));

    let async_panic = commands
        .read::<(), _>(|view| {
            Box::pin(async move {
                let _ = view.get("docs", "ok").await?;
                panic!("async read panic");
            })
        })
        .await;
    assert!(matches!(async_panic, Err(Error::Command(_))));

    // Readers remain healthy and return committed state after all failures/panics.
    for _ in 0..10 {
        let val = commands
            .read(|view| Box::pin(async move { Ok(view.get("docs", "ok").await?) }))
            .await
            .unwrap();
        assert_eq!(val, Some(json!({"alive": true})));
    }
}

#[tokio::test]
async fn view_get_many_fetches_across_chunks_deduplicates_and_isolates_namespaces() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::open(tmp.path().join("get_many.db").to_str().unwrap()).await.unwrap();
    let tenant_a = db.commands("tenant-a", &["docs"]).unwrap();
    let tenant_b = db.commands("tenant-b", &["docs"]).unwrap();

    // Insert 250 documents in tenant-a (spanning 3 MAX_BATCH_SIZE=100 chunks)
    // and one colliding key in tenant-b.
    for batch in 0..3 {
        let start = batch * 100;
        let end = (start + 100).min(250);
        tenant_a
            .execute(move |_| {
                Box::pin(async move {
                    let writes = (start..end)
                        .map(|i| Write::put("docs", format!("k-{i:03}"), json!({"i": i})))
                        .collect();
                    Ok(Decision::Commit { writes, reply: Value::Null })
                })
            })
            .await
            .unwrap();
    }
    tenant_b
        .execute(|_| {
            Box::pin(async {
                Ok(Decision::Commit {
                    writes: vec![Write::put("docs", "k-000", json!({"tenant": "b"}))],
                    reply: Value::Null,
                })
            })
        })
        .await
        .unwrap();

    let (empty, all, subset_b) = (
        tenant_a
            .read(|view| {
                Box::pin(async move {
                    let keys: [&str; 0] = [];
                    Ok(view.get_many("docs", &keys).await?)
                })
            })
            .await
            .unwrap(),
        tenant_a
            .read(|view| {
                Box::pin(async move {
                    let mut keys: Vec<String> = (0..250).map(|i| format!("k-{i:03}")).collect();
                    // Add duplicates and missing keys.
                    keys.push("k-000".into());
                    keys.push("k-249".into());
                    keys.push("missing-1".into());
                    keys.push("missing-2".into());
                    Ok(view.get_many("docs", &keys).await?)
                })
            })
            .await
            .unwrap(),
        tenant_b
            .read(|view| {
                Box::pin(async move { Ok(view.get_many("docs", &["k-000", "k-001"]).await?) })
            })
            .await
            .unwrap(),
    );

    assert!(empty.is_empty());
    assert_eq!(all.len(), 250);
    assert_eq!(all["k-000"], json!({"i": 0}));
    assert_eq!(all["k-249"], json!({"i": 249}));
    assert!(!all.contains_key("missing-1"));
    assert_eq!(subset_b.len(), 1);
    assert_eq!(subset_b["k-000"], json!({"tenant": "b"}));

    // Undeclared collection must be rejected even on empty key slice.
    let undeclared = tenant_a
        .read(|view| {
            Box::pin(async move {
                let keys: [&str; 0] = [];
                Ok(view.get_many("other", &keys).await?)
            })
        })
        .await;
    assert!(matches!(undeclared, Err(Error::Command(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "profiling harness for issue #323; run with --release -- --ignored --nocapture"]
async fn profile_ten_thousand_gets() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("perf.db");
    let db = Database::open(path.to_str().unwrap()).await.unwrap();
    let commands = db.commands("bench", &["docs"]).unwrap();

    // 10,000 documents (~2.2 KB each -> ~22 MB working set, exceeding SQLite's default 8 MB cache).
    let payload = "x".repeat(2048);
    for batch in 0..100 {
        let p = payload.clone();
        commands
            .execute(move |_| {
                Box::pin(async move {
                    let writes = (0..100)
                        .map(|i| {
                            let id = format!("doc-{:05}", batch * 100 + i);
                            Write::put("docs", id, json!({ "n": batch * 100 + i, "body": p }))
                        })
                        .collect();
                    Ok(Decision::Commit { writes, reply: json!(true) })
                })
            })
            .await
            .unwrap();
    }

    for run in 1..=3 {
        let (s0, r0) = read_proc_io();
        let t0 = Instant::now();
        let found = commands
            .execute(|view| {
                Box::pin(async move {
                    let mut count = 0u64;
                    for i in 0..10_000 {
                        let key = format!("doc-{i:05}");
                        if view.get("docs", &key).await?.is_some() {
                            count += 1;
                        }
                    }
                    Ok(Decision::Read(json!(count)))
                })
            })
            .await
            .unwrap();
        let dt = t0.elapsed();
        let (s1, r1) = read_proc_io();
        assert_eq!(found, json!(10_000));
        println!(
            "AFTER execute(10k view.get, 22MB) run {run}: wall={:.2} ms ({:.2} us/get) syscr={} rchar={} KB",
            dt.as_secs_f64() * 1000.0,
            dt.as_secs_f64() * 1_000_000.0 / 10_000.0,
            s1.saturating_sub(s0),
            r1.saturating_sub(r0) / 1024
        );
    }

    for run in 1..=3 {
        let (s0, r0) = read_proc_io();
        let t0 = Instant::now();
        let found = commands
            .read(|view| {
                Box::pin(async move {
                    let mut count = 0u64;
                    for i in 0..10_000 {
                        let key = format!("doc-{i:05}");
                        if view.get("docs", &key).await?.is_some() {
                            count += 1;
                        }
                    }
                    Ok(count)
                })
            })
            .await
            .unwrap();
        let dt = t0.elapsed();
        let (s1, r1) = read_proc_io();
        assert_eq!(found, 10_000);
        println!(
            "AFTER read(10k view.get, 22MB)    run {run}: wall={:.2} ms ({:.2} us/get) syscr={} rchar={} KB",
            dt.as_secs_f64() * 1000.0,
            dt.as_secs_f64() * 1_000_000.0 / 10_000.0,
            s1.saturating_sub(s0),
            r1.saturating_sub(r0) / 1024
        );
    }

    let all_keys: Vec<String> = (0..10_000).map(|i| format!("doc-{i:05}")).collect();
    for run in 1..=3 {
        let keys = all_keys.clone();
        let (s0, r0) = read_proc_io();
        let t0 = Instant::now();
        let found = commands
            .read(move |view| {
                Box::pin(async move { Ok(view.get_many("docs", &keys).await?.len()) })
            })
            .await
            .unwrap();
        let dt = t0.elapsed();
        let (s1, r1) = read_proc_io();
        assert_eq!(found, 10_000);
        println!(
            "AFTER read(10k get_many, 22MB)    run {run}: wall={:.2} ms ({:.2} us/key) syscr={} rchar={} KB",
            dt.as_secs_f64() * 1000.0,
            dt.as_secs_f64() * 1_000_000.0 / 10_000.0,
            s1.saturating_sub(s0),
            r1.saturating_sub(r0) / 1024
        );
    }

    // 4 parallel `Commands::read` calls each reading 10,000 keys with `get_many`.
    let t0 = Instant::now();
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let commands = commands.clone();
        let keys = all_keys.clone();
        set.spawn(async move {
            commands
                .read(move |view| {
                    Box::pin(async move { Ok(view.get_many("docs", &keys).await?.len()) })
                })
                .await
                .unwrap()
        });
    }
    while let Some(res) = set.join_next().await {
        assert_eq!(res.unwrap(), 10_000);
    }
    let dt = t0.elapsed();
    println!(
        "AFTER 4x parallel read(10k get_many, 22MB): total wall={:.2} ms",
        dt.as_secs_f64() * 1000.0
    );
}
