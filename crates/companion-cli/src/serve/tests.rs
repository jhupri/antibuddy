use super::*;

#[test]
fn resolve_proxy_role_never_returns_sidecar() {
    assert_eq!(resolve_proxy_role(&ServeOptions::default()), "standalone");
    assert_eq!(
        resolve_proxy_role(&ServeOptions {
            adopt_running: true,
            ..Default::default()
        }),
        "standalone"
    );
    assert_eq!(
        resolve_proxy_role(&ServeOptions {
            idle_shutdown_secs: Some(1800),
            ..Default::default()
        }),
        "bootstrap"
    );
    assert_eq!(
        resolve_proxy_role(&ServeOptions {
            watch_pid: Some(42),
            ..Default::default()
        }),
        "bootstrap"
    );
    assert_eq!(
        resolve_proxy_role(&ServeOptions {
            replace_stale: true,
            ..Default::default()
        }),
        "bootstrap"
    );
}

#[test]
fn adopt_recovery_backoff_is_immediate_then_bounded_exponential_and_resets_on_healthy() {
    let t0 = Instant::now();
    let mut backoff = AdoptRecoveryBackoff::default();

    assert!(backoff.is_ready(t0));
    assert_eq!(backoff.current_cooldown(), Duration::ZERO);

    backoff.record_attempt(t0);
    assert_eq!(backoff.current_cooldown(), Duration::from_secs(2));
    assert!(!backoff.is_ready(t0 + Duration::from_millis(1999)));
    assert!(backoff.is_ready(t0 + Duration::from_secs(2)));

    let t1 = t0 + Duration::from_secs(2);
    backoff.record_attempt(t1);
    assert_eq!(backoff.current_cooldown(), Duration::from_secs(4));
    assert!(!backoff.is_ready(t1 + Duration::from_secs(3)));
    assert!(backoff.is_ready(t1 + Duration::from_secs(4)));

    let t2 = t1 + Duration::from_secs(4);
    backoff.record_attempt(t2);
    assert_eq!(backoff.current_cooldown(), Duration::from_secs(8));

    let t3 = t2 + Duration::from_secs(8);
    backoff.record_attempt(t3);
    assert_eq!(backoff.current_cooldown(), Duration::from_secs(16));

    let t4 = t3 + Duration::from_secs(16);
    backoff.record_attempt(t4);
    assert_eq!(backoff.current_cooldown(), Duration::from_secs(30));

    // Further consecutive failures stay capped at ADOPT_RECOVERY_MAX_BACKOFF (30s).
    let t5 = t4 + Duration::from_secs(30);
    backoff.record_attempt(t5);
    assert_eq!(backoff.current_cooldown(), Duration::from_secs(30));

    // Healthy /health resets backoff so future crashes recover immediately.
    backoff.reset();
    assert_eq!(backoff.current_cooldown(), Duration::ZERO);
    assert!(backoff.is_ready(t5));
}

#[tokio::test]
async fn acquire_port_startup_lock_cancels_cleanly_on_shutdown_signal() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let port = 4141;
    let addr: std::net::SocketAddr = ([127, 0, 0, 1], port).into();
    let _held_guard = PortStartupLockGuard::try_acquire(temp.path(), port)
        .expect("acquire")
        .expect("lock held");

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let mut shutdown_fut = Box::pin(async move {
        let _ = rx.await;
    });

    let trigger = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(25)).await;
        let _ = tx.send(());
    });

    let started = Instant::now();
    let outcome = acquire_port_startup_lock_with_timeout(
        temp.path(),
        port,
        addr,
        None,
        "0.1.0",
        &mut shutdown_fut,
        Duration::from_secs(2),
        Duration::from_millis(10),
        Duration::from_millis(100),
    )
    .await
    .expect("shutdown cancellation must exit cleanly");
    let _ = trigger.await;

    assert!(matches!(outcome, StartupLockOutcome::ExitClean));
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "cancellation must wake promptly: {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn acquire_port_startup_lock_times_out_with_bind_timed_out() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let port = 4141;
    let addr: std::net::SocketAddr = ([127, 0, 0, 1], port).into();
    let _held_guard = PortStartupLockGuard::try_acquire(temp.path(), port)
        .expect("acquire")
        .expect("lock held");

    let mut shutdown_fut = Box::pin(std::future::pending::<()>());
    let err = acquire_port_startup_lock_with_timeout(
        temp.path(),
        port,
        addr,
        None,
        "0.1.0",
        &mut shutdown_fut,
        Duration::from_millis(80),
        Duration::from_millis(10),
        Duration::from_millis(100),
    )
    .await
    .err()
    .expect("held lock must time out");

    match err {
        CliError::Proxy(ProxyError::Bind {
            addr: err_addr,
            source,
        }) => {
            assert_eq!(err_addr, addr);
            assert_eq!(source.kind(), ErrorKind::TimedOut);
        }
        other => panic!("expected ProxyError::Bind TimedOut, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn acquire_port_startup_lock_replace_stale_timeout_exits_cleanly_only_on_matching_version() {
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::routing::get;

    let match_version = Arc::new(AtomicBool::new(true));
    let match_flag = Arc::clone(&match_version);
    let router = axum::Router::new().route(
        "/health",
        get(move || {
            let is_match = match_flag.load(Ordering::SeqCst);
            async move {
                let ver = if is_match { "1.2.3" } else { "0.0.1-stale" };
                axum::Json(companion_core::HealthResponse::ok(ver))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let addr: std::net::SocketAddr = ([127, 0, 0, 1], port).into();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    tokio::task::yield_now().await;

    let temp = tempfile::TempDir::new().expect("tempdir");
    let _held_guard = PortStartupLockGuard::try_acquire(temp.path(), port)
        .expect("acquire")
        .expect("lock held");
    let probe = LoopbackProxyClient::with_default_timeouts().expect("probe");
    let mut shutdown_fut = Box::pin(std::future::pending::<()>());

    // 1. Matching version on /health after timeout -> ExitClean.
    let outcome = acquire_port_startup_lock_with_timeout(
        temp.path(),
        port,
        addr,
        Some(&probe),
        "1.2.3",
        &mut shutdown_fut,
        Duration::from_millis(80),
        Duration::from_millis(10),
        Duration::from_millis(1000),
    )
    .await
    .expect("matching version must exit cleanly");
    assert!(matches!(outcome, StartupLockOutcome::ExitClean));

    // 2. Stale/mismatched version on /health after timeout -> fail closed TimedOut.
    match_version.store(false, Ordering::SeqCst);
    let err = acquire_port_startup_lock_with_timeout(
        temp.path(),
        port,
        addr,
        Some(&probe),
        "1.2.3",
        &mut shutdown_fut,
        Duration::from_millis(80),
        Duration::from_millis(10),
        Duration::from_millis(1000),
    )
    .await
    .err()
    .expect("mismatched version on timeout must fail closed");
    handle.abort();

    assert!(matches!(
        err,
        CliError::Proxy(ProxyError::Bind { addr: err_addr, source })
            if err_addr == addr && source.kind() == ErrorKind::TimedOut
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn probe_stale_companion_health_retries_only_transient_timeout_or_connect() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use axum::routing::get;

    // 1. Slow first /health (Timeout) followed by healthy stale response -> retries and succeeds.
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&hits);
    let retry_router = axum::Router::new().route(
        "/health",
        get(move || {
            let n = hits_clone.fetch_add(1, Ordering::SeqCst) + 1;
            async move {
                if n == 1 {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                axum::Json(companion_core::HealthResponse::ok("0.0.1-stale"))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind retry server");
    let port = listener.local_addr().expect("addr").port();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, retry_router).await;
    });
    tokio::task::yield_now().await;

    let probe = LoopbackProxyClient::with_default_timeouts().expect("probe");
    let mut shutdown_fut = Box::pin(std::future::pending::<()>());
    let outcome = probe_stale_companion_health(
        &probe,
        port,
        &mut shutdown_fut,
        Duration::from_millis(1_200),
        Duration::from_millis(80),
        Duration::from_millis(15),
    )
    .await;
    handle.abort();

    match outcome {
        ReplaceStaleHealthProbe::Companion(health) => {
            assert_eq!(health.version, "0.0.1-stale");
        }
        ReplaceStaleHealthProbe::NotCompanion => panic!("expected Companion after retry"),
        ReplaceStaleHealthProbe::Shutdown => panic!("unexpected Shutdown"),
    }
    assert!(
        hits.load(Ordering::SeqCst) >= 2,
        "expected at least 2 probes after transient timeout"
    );

    // 2. Non-transient responses fail closed immediately (single probe, no retry loop).
    for case in ["404", "302", "invalid_json", "degraded", "proto_zero"] {
        let case_hits = Arc::new(AtomicUsize::new(0));
        let case_hits_clone = Arc::clone(&case_hits);
        let router = axum::Router::new().route(
            "/health",
            get(move || {
                case_hits_clone.fetch_add(1, Ordering::SeqCst);
                async move {
                    match case {
                        "404" => StatusCode::NOT_FOUND.into_response(),
                        "302" => (
                            StatusCode::FOUND,
                            [(axum::http::header::LOCATION, "http://127.0.0.1/other")],
                        )
                            .into_response(),
                        "invalid_json" => (StatusCode::OK, "not-json").into_response(),
                        "degraded" => {
                            let mut h = companion_core::HealthResponse::ok("0.0.1-stale");
                            h.status = "degraded".to_string();
                            axum::Json(h).into_response()
                        }
                        "proto_zero" => {
                            let mut h = companion_core::HealthResponse::ok("0.0.1-stale");
                            h.protocol_version = 0;
                            axum::Json(h).into_response()
                        }
                        _ => unreachable!(),
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind fail-closed server");
        let port = listener.local_addr().expect("addr").port();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        tokio::task::yield_now().await;

        let started = Instant::now();
        let outcome = probe_stale_companion_health(
            &probe,
            port,
            &mut shutdown_fut,
            Duration::from_millis(1_500),
            Duration::from_millis(750),
            Duration::from_millis(25),
        )
        .await;
        handle.abort();

        assert!(
            matches!(outcome, ReplaceStaleHealthProbe::NotCompanion),
            "case {case} must fail closed as NotCompanion"
        );
        assert_eq!(
            case_hits.load(Ordering::SeqCst),
            1,
            "case {case} must not retry after non-transient response"
        );
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "case {case} took {:?}, expected immediate fail-closed",
            started.elapsed()
        );
    }

    // 3. Connect error retries and exits promptly on shutdown signal.
    let closed_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind closed");
    let closed_port = closed_listener.local_addr().expect("addr").port();
    drop(closed_listener);

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let mut cancel_fut = Box::pin(async move {
        let _ = rx.await;
    });
    let trigger = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let _ = tx.send(());
    });
    let outcome = probe_stale_companion_health(
        &probe,
        closed_port,
        &mut cancel_fut,
        Duration::from_millis(1_500),
        Duration::from_millis(750),
        Duration::from_millis(50),
    )
    .await;
    let _ = trigger.await;
    assert!(matches!(outcome, ReplaceStaleHealthProbe::Shutdown));
}

#[test]
fn migrate_startup_provider_suite_exposes_legacy_openrouter_auth_with_default_config() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let config_path = tmp.path().join("config.json");
    let auth_dir = tmp.path().join("auth");
    std::fs::create_dir_all(&auth_dir).expect("auth dir");
    std::fs::write(
        auth_dir.join(companion_core::OPENROUTER_AUTH_FILENAME),
        r#"{"schema_version":1,"api_key":"sk-or-v1-legacy-only-1234"}"#,
    )
    .expect("legacy OpenRouter auth");
    let mut config = companion_core::Config::default();
    config
        .save_secure(&config_path)
        .expect("save default config");

    migrate_startup_provider_suite(&config_path, &mut config).expect("migrate startup");

    assert_eq!(config.providers.openrouter_accounts.len(), 1);
    assert_eq!(config.providers.openrouter_accounts[0].id, "openrouter");
    let store = FileAuthStore::for_config_path(&config_path).expect("auth store");
    assert_eq!(
        store
            .load_openrouter_account("openrouter")
            .expect("load account")
            .expect("migrated key")
            .api_key
            .expose(),
        "sk-or-v1-legacy-only-1234"
    );
}

#[test]
fn migrate_startup_provider_suite_preserves_existing_auth_and_usage_db() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let config_path = tmp.path().join("config.json");
    let auth_dir = tmp.path().join("auth");
    let custom_dir = auth_dir.join(companion_core::CUSTOM_AUTH_DIR_NAME);
    std::fs::create_dir_all(&custom_dir).expect("custom dir");

    std::fs::write(
        auth_dir.join(companion_core::OPENROUTER_AUTH_FILENAME),
        r#"{"schema_version":1,"api_key":"sk-or-v1-legacy-startup-1234"}"#,
    )
    .expect("legacy openrouter auth");
    for retired in [
        companion_core::GEMINI_AUTH_FILENAME,
        companion_core::CODEX_AUTH_FILENAME,
        companion_core::OLLAMA_AUTH_FILENAME,
        companion_core::OPENCODE_GO_AUTH_FILENAME,
    ] {
        std::fs::write(auth_dir.join(retired), "{}").expect("retired auth");
    }
    let custom_file = custom_dir.join("vllm.json");
    std::fs::write(
        &custom_file,
        r#"{"schema_version":1,"api_key":"sk-custom-keep"}"#,
    )
    .expect("custom auth");
    let usage_db = auth_dir.join(companion_core::USAGE_DB_FILENAME);
    std::fs::write(&usage_db, b"sqlite-placeholder").expect("usage db");

    let mut cfg = companion_core::Config::default();
    cfg.providers.openrouter.enabled_models = vec!["openai/gpt-4o".to_string()];
    cfg.save_secure(&config_path).expect("save legacy config");
    let mut cfg = crate::load_config_checked(&config_path).expect("load legacy config");

    crate::precheck_existing_auth_dir(&config_path).expect("precheck legacy auth dir");
    migrate_startup_provider_suite(&config_path, &mut cfg).expect("first migration");
    assert_eq!(cfg.providers.openrouter_accounts.len(), 1);
    assert_eq!(cfg.providers.openrouter_accounts[0].id, "openrouter");

    let reloaded =
        companion_core::Config::load_or_default(&config_path).expect("reload migrated config");
    assert_eq!(reloaded.providers.openrouter_accounts.len(), 1);

    let store = FileAuthStore::for_config_path(&config_path).expect("auth store");
    let migrated_or = store
        .load_openrouter_account("openrouter")
        .expect("load migrated openrouter account")
        .expect("migrated credentials exist");
    assert_eq!(migrated_or.api_key.expose(), "sk-or-v1-legacy-startup-1234");
    assert!(
        !auth_dir
            .join(companion_core::OPENROUTER_AUTH_FILENAME)
            .exists()
    );
    for retired in [
        companion_core::GEMINI_AUTH_FILENAME,
        companion_core::CODEX_AUTH_FILENAME,
        companion_core::OLLAMA_AUTH_FILENAME,
        companion_core::OPENCODE_GO_AUTH_FILENAME,
    ] {
        assert!(
            auth_dir.join(retired).exists(),
            "{retired} must be preserved"
        );
    }
    assert!(
        custom_file.exists(),
        "custom credentials must remain intact"
    );
    assert!(usage_db.exists(), "usage.db must remain intact");

    // Second run is a no-op and precheck handles the new account directory layout cleanly.
    let mtime_before = std::fs::metadata(&config_path)
        .expect("meta before")
        .modified()
        .ok();
    crate::precheck_existing_auth_dir(&config_path).expect("precheck migrated auth dir");
    migrate_startup_provider_suite(&config_path, &mut cfg).expect("second migration");
    let mtime_after = std::fs::metadata(&config_path)
        .expect("meta after")
        .modified()
        .ok();
    assert_eq!(
        mtime_before, mtime_after,
        "second startup must not rewrite config"
    );
}

#[test]
fn precheck_existing_auth_dir_rejects_non_regular_account_entries() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let config_path = tmp.path().join("config.json");
    let bad_entry = tmp
        .path()
        .join("auth")
        .join("magpie_accounts")
        .join("nested-dir");
    std::fs::create_dir_all(&bad_entry).expect("create nested dir");

    let err = crate::precheck_existing_auth_dir(&config_path)
        .expect_err("non-regular entry inside magpie_accounts must be rejected");
    assert!(matches!(err, CliError::InvalidAuthPath { .. }));
}
