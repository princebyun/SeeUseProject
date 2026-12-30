mod hub;
mod parse;
mod rpc;

pub use hub::{
    antigravity_bin_dir, antigravity_binary_path, antigravity_daemon_dir,
    detect_antigravity_in_home, detect_antigravity_with_checker, discover_live_hubs_in_dir,
    is_agy_image_path, is_pid_running_agy_in_home, AntigravityDetection, HubConnectionInfo,
};
pub use parse::{
    parse_antigravity_quota_summary, parse_antigravity_user_status, AntigravityFetchOutcome,
};
pub use rpc::{
    build_https_loopback_client, build_plain_loopback_client, fetch_antigravity_quota_from_home,
    ANTIGRAVITY_NOT_RUNNING_HINT,
};

#[cfg(test)]
mod tests {
    use super::parse::infer_cycle_from_reset_delta;
    use super::rpc::{
        cached_https_loopback_client, cached_plain_loopback_client, fetch_antigravity_from_origin,
        fetch_antigravity_quota_from_hubs, validate_allowed_rpc_path, GET_USER_STATUS_PATH,
        RETRIEVE_USER_QUOTA_SUMMARY_PATH,
    };
    use super::*;
    use crate::models::WindowKind;
    use crate::providers::ProviderFetchError;
    use crate::test_support::serve_sequence;
    use std::fs;
    use std::path::Path;
    use std::thread;
    use std::time::Duration;
    use tempfile::tempdir;
    use tokio::net::TcpListener;

    fn sanitize_error_text(text: &str, csrf_token: &str) -> String {
        if csrf_token.is_empty() {
            return text.to_string();
        }
        text.replace(csrf_token, "[REDACTED]")
    }

    const REDACTED_USER_STATUS_FIXTURE: &str = r#"{
      "userStatus": {
        "name": "Test User",
        "email": "user@example.com",
        "profilePictureUrl": "https://example.invalid/avatar.png",
        "userTier": {
          "description": "Google AI Pro"
        },
        "planStatus": {
          "planInfo": {
            "planName": "Pro"
          }
        },
        "cascadeModelConfigData": {
          "clientModelConfigs": [
            {
              "label": "Gemini 4 Neon (High)",
              "quotaInfo": {
                "remainingFraction": 0.3254452,
                "resetTime": "2026-12-07T08:53:40Z"
              }
            },
            {
              "label": "Gemini 4 Carbon (High)",
              "quotaInfo": {
                "remainingFraction": 0.3254452,
                "resetTime": "2026-12-07T08:53:40Z"
              }
            },
            {
              "label": "Orchestrator (Neon)",
              "quotaInfo": {
                "remainingFraction": 0.3254452,
                "resetTime": "2026-12-07T08:53:40Z"
              }
            },
            {
              "label": "Claude Opus 5.5 (High)",
              "quotaInfo": {
                "remainingFraction": 1.0,
                "resetTime": "2026-12-07T12:33:51Z"
              }
            },
            {
              "label": "Claude Sonnet 5.5 (High)",
              "quotaInfo": {
                "remainingFraction": 1.0,
                "resetTime": "2026-12-07T12:33:51Z"
              }
            }
          ]
        }
      }
    }"#;

    const REDACTED_QUOTA_SUMMARY_FIXTURE: &str = r#"{
      "response": {
        "groups": [
          {
            "displayName": "Gemini Models",
            "description": "Models within this group: Gemini 4 Neon, Gemini 4 Carbon, Gemini 4 Hydrogen, Orchestrator (Neon), Orchestrator (Carbon), Orchestrator (Argon)",
            "buckets": [
              {
                "bucketId": "synthetic-bucket-gemini-weekly",
                "displayName": "Weekly Limit Remaining",
                "description": "You have used some of your weekly limit.",
                "window": "weekly",
                "remainingFraction": 0.60,
                "resetTime": "2026-12-11T01:00:00Z"
              },
              {
                "bucketId": "synthetic-bucket-gemini-5h",
                "displayName": "Five Hour Limit Remaining",
                "description": "You have used some of your 5-hour limit.",
                "window": "5h",
                "remainingFraction": 0.35,
                "resetTime": "2026-12-07T08:53:40Z"
              }
            ]
          },
          {
            "displayName": "Claude and GPT models",
            "description": "Models within this group: Claude Opus 5.5, Claude Sonnet 5.5",
            "buckets": [
              {
                "bucketId": "synthetic-bucket-claude-weekly",
                "displayName": "Weekly Limit Remaining",
                "window": "weekly",
                "remainingFraction": 1.0
              },
              {
                "bucketId": "synthetic-bucket-claude-5h",
                "displayName": "Five Hour Limit Remaining",
                "window": "5h",
                "remainingFraction": 1.0
              }
            ]
          }
        ],
        "bankedResets": []
      }
    }"#;

    #[test]
    fn discovers_newest_live_hub_ignores_dead_pids_and_never_deletes_files() {
        let dir = tempdir().unwrap();
        let daemon_dir = antigravity_daemon_dir(dir.path());
        fs::create_dir_all(&daemon_dir).unwrap();

        let dead_path = daemon_dir.join("hub_10001.json");
        let old_live_path = daemon_dir.join("hub_10002.json");
        let new_live_path = daemon_dir.join("hub_10003.json");
        let unrelated_path = daemon_dir.join("other.json");

        fs::write(
            &dead_path,
            r#"{"pid":9999,"httpPort":10001,"httpsPort":20001,"lsVersion":"2.38.0","csrfToken":"tok-dead"}"#,
        )
        .unwrap();
        fs::write(
            &old_live_path,
            r#"{"pid":1111,"httpPort":10002,"httpsPort":20002,"lsVersion":"2.37.0","csrfToken":"tok-old-live"}"#,
        )
        .unwrap();
        // Ensure distinct mtime on Windows filesystem
        thread::sleep(Duration::from_millis(25));
        fs::write(
            &new_live_path,
            r#"{"pid":2222,"httpPort":10003,"httpsPort":20003,"lsVersion":"2.38.0","csrfToken":"tok-new-live"}"#,
        )
        .unwrap();
        fs::write(&unrelated_path, r#"{"pid":2222}"#).unwrap();

        let hubs = discover_live_hubs_in_dir(&daemon_dir, |pid| pid == 1111 || pid == 2222);
        assert_eq!(hubs.len(), 2);
        assert_eq!(hubs[0].pid, 2222);
        assert_eq!(hubs[0].http_port, Some(10003));
        assert_eq!(hubs[0].https_port, Some(20003));
        assert_eq!(hubs[1].pid, 1111);

        // Must never delete stale hub files owned by Antigravity
        assert!(dead_path.exists());
        assert!(old_live_path.exists());
        assert!(new_live_path.exists());
    }

    #[test]
    fn redacts_csrf_token_in_debug_and_error_text() {
        let secret = "csrf-super-secret-0000-1111-2222";
        let hub = HubConnectionInfo {
            pid: 4242,
            http_port: Some(12345),
            https_port: Some(12346),
            ls_version: Some("2.38.0".to_string()),
            csrf_token: secret.to_string(),
            modified_at: None,
            file_name: "hub_12345.json".to_string(),
        };

        let dbg = format!("{hub:?}");
        assert!(!dbg.contains(secret));
        assert!(dbg.contains("[REDACTED]"));

        let scrubbed = sanitize_error_text(&format!("request failed with {secret}"), secret);
        assert!(!scrubbed.contains(secret));
        assert!(scrubbed.contains("[REDACTED]"));
    }

    #[test]
    fn cached_loopback_clients_reuse_singleton_instances() {
        let p1 = cached_plain_loopback_client().unwrap() as *const reqwest::Client;
        let p2 = cached_plain_loopback_client().unwrap() as *const reqwest::Client;
        assert_eq!(p1, p2);

        let h1 = cached_https_loopback_client().unwrap() as *const reqwest::Client;
        let h2 = cached_https_loopback_client().unwrap() as *const reqwest::Client;
        assert_eq!(h1, h2);
        assert_ne!(p1, h1);
    }

    #[test]
    fn parses_redacted_fixture_extracting_gemini_pool_only_with_inferred_5h_cycle() {
        let outcome = parse_antigravity_user_status(
            "acct-agy-1",
            REDACTED_USER_STATUS_FIXTURE,
            "2026-12-07T07:00:00Z",
            Some("2.38.0"),
        )
        .unwrap();

        assert_eq!(
            outcome.discovered_plan_label.as_deref(),
            Some("Google AI Pro")
        );
        assert_eq!(
            outcome.discovered_email.as_deref(),
            Some("user@example.com")
        );
        // Claude pool hidden; all Gemini + Orchestrator entries sharing quota collapse into 1 window
        assert_eq!(outcome.snapshot.windows.len(), 1);
        let win = &outcome.snapshot.windows[0];
        assert_eq!(win.label, "Gemini 통합 한도");
        assert_eq!(win.short_label, "Gemini");
        // Reset is 1h 53m ahead (<= 5h 5m) -> inferred Rolling5h with 18,000s cycle for Pace Marker
        assert_eq!(win.window_kind, WindowKind::Rolling5h);
        assert_eq!(win.cycle_duration_seconds, Some(18_000));
        assert!((win.remaining_percent - 32.54452).abs() < 1e-4);
        assert!((win.used_percent - 67.45548).abs() < 1e-4);
        assert_eq!(win.resets_at.as_deref(), Some("2026-12-07T08:53:40Z"));
        assert!((outcome.snapshot.peak_used_percent - 67.45548).abs() < 1e-4);
    }

    #[test]
    fn parses_synthetic_quota_summary_into_5h_and_weekly_gemini_windows_only() {
        let windows = parse_antigravity_quota_summary(
            REDACTED_QUOTA_SUMMARY_FIXTURE,
            "2026-12-07T07:00:00Z",
            Some("2.38.0"),
        )
        .unwrap();

        // Claude group hidden; 5h ordered before weekly
        assert_eq!(windows.len(), 2);

        let w5h = &windows[0];
        assert_eq!(w5h.window_id, "antigravity_gemini_5h");
        assert_eq!(w5h.label, "Gemini 5h 한도");
        assert_eq!(w5h.short_label, "5h");
        assert_eq!(w5h.window_kind, WindowKind::Rolling5h);
        assert_eq!(w5h.cycle_duration_seconds, Some(18_000));
        assert!((w5h.used_percent - 65.0).abs() < 1e-4);
        assert!((w5h.remaining_percent - 35.0).abs() < 1e-4);
        assert_eq!(w5h.resets_at.as_deref(), Some("2026-12-07T08:53:40Z"));

        let w7d = &windows[1];
        assert_eq!(w7d.window_id, "antigravity_gemini_weekly");
        assert_eq!(w7d.label, "Gemini 주간 한도");
        assert_eq!(w7d.short_label, "7d");
        assert_eq!(w7d.window_kind, WindowKind::Weekly7d);
        assert_eq!(w7d.cycle_duration_seconds, Some(604_800));
        assert!((w7d.used_percent - 40.0).abs() < 1e-4);
        assert!((w7d.remaining_percent - 60.0).abs() < 1e-4);
        assert_eq!(w7d.resets_at.as_deref(), Some("2026-12-11T01:00:00Z"));
    }

    #[test]
    fn quota_summary_skips_disabled_and_amount_only_and_handles_proto3_zero() {
        let fixture = r#"{
          "response": {
            "groups": [
              {
                "displayName": "Gemini Models",
                "buckets": [
                  {
                    "displayName": "Disabled Bucket",
                    "window": "5h",
                    "remainingFraction": 0.5,
                    "disabled": true,
                    "resetTime": "2026-12-07T08:00:00Z"
                  },
                  {
                    "displayName": "Amount Only",
                    "window": "5h",
                    "remainingAmount": "500",
                    "resetTime": "2026-12-07T08:00:00Z"
                  },
                  {
                    "displayName": "Exhausted 5h",
                    "window": "5h",
                    "resetTime": "2026-12-07T09:00:00Z"
                  }
                ]
              }
            ]
          }
        }"#;

        let windows =
            parse_antigravity_quota_summary(fixture, "2026-12-07T07:00:00Z", Some("2.38.0"))
                .unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].window_id, "antigravity_gemini_5h");
        assert_eq!(windows[0].used_percent, 100.0);
        assert_eq!(windows[0].remaining_percent, 0.0);
    }

    #[test]
    fn infers_cycle_thresholds_from_reset_delta() {
        let now = "2026-12-07T07:00:00Z";
        // Exactly 5h 5m -> Rolling5h
        assert_eq!(
            infer_cycle_from_reset_delta(Some("2026-12-07T12:05:00Z"), now),
            (WindowKind::Rolling5h, Some(18_000))
        );
        // 5h 6m -> Unknown (between 5h5m and 24h)
        assert_eq!(
            infer_cycle_from_reset_delta(Some("2026-12-07T12:06:00Z"), now),
            (WindowKind::Unknown, None)
        );
        // Exactly 24h -> Unknown
        assert_eq!(
            infer_cycle_from_reset_delta(Some("2026-12-08T07:00:00Z"), now),
            (WindowKind::Unknown, None)
        );
        // 24h 1m -> Weekly7d
        assert_eq!(
            infer_cycle_from_reset_delta(Some("2026-12-08T07:01:00Z"), now),
            (WindowKind::Weekly7d, Some(604_800))
        );
        // Missing or past timestamp -> Unknown
        assert_eq!(
            infer_cycle_from_reset_delta(None, now),
            (WindowKind::Unknown, None)
        );
        assert_eq!(
            infer_cycle_from_reset_delta(Some("2026-12-07T06:59:00Z"), now),
            (WindowKind::Unknown, None)
        );
    }

    #[test]
    fn rpc_allowlist_permits_only_two_readonly_methods_and_blocks_claim_reset() {
        assert_eq!(
            validate_allowed_rpc_path(GET_USER_STATUS_PATH).unwrap(),
            GET_USER_STATUS_PATH
        );
        assert_eq!(
            validate_allowed_rpc_path(RETRIEVE_USER_QUOTA_SUMMARY_PATH).unwrap(),
            RETRIEVE_USER_QUOTA_SUMMARY_PATH
        );
        assert!(validate_allowed_rpc_path(
            "/exa.language_server_pb.LanguageServerService/ClaimBankedQuotaReset"
        )
        .is_err());
        assert!(validate_allowed_rpc_path(
            "/exa.language_server_pb.LanguageServerService/LoadCodeAssist"
        )
        .is_err());
    }

    #[test]
    fn proto3_omitted_remaining_fraction_with_reset_time_means_100_percent_used() {
        let fixture = r#"{
          "userStatus": {
            "cascadeModelConfigData": {
              "clientModelConfigs": [
                {
                  "label": "Gemini 4 Neon (High)",
                  "quotaInfo": {
                    "resetTime": "2026-12-07T08:53:40Z"
                  }
                }
              ]
            }
          }
        }"#;

        let outcome = parse_antigravity_user_status(
            "acct-agy-2",
            fixture,
            "2026-12-07T07:00:00Z",
            Some("2.38.0"),
        )
        .unwrap();

        assert_eq!(outcome.snapshot.windows.len(), 1);
        assert_eq!(outcome.snapshot.windows[0].used_percent, 100.0);
        assert_eq!(outcome.snapshot.windows[0].remaining_percent, 0.0);
    }

    #[test]
    fn parse_error_names_ls_version_on_unexpected_shape() {
        let err = parse_antigravity_user_status(
            "acct-agy-3",
            r#"{"unexpected":true}"#,
            "2026-12-07T07:00:00Z",
            Some("2.99.0"),
        )
        .unwrap_err();

        match err {
            ProviderFetchError::Parse(msg) => {
                assert!(msg.contains("2.99.0"), "expected lsVersion in error: {msg}");
            }
            other => panic!("expected Parse error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn loopback_poll_uses_two_allowed_rpcs_and_handles_summary_fallback_and_401() {
        let client = build_plain_loopback_client().unwrap();
        let token = "test-csrf-token-redacted";

        // 1. Happy path: GetUserStatus followed by RetrieveUserQuotaSummary -> 5h + weekly windows
        let (origin_ok, server_ok) = serve_sequence(vec![
            ("HTTP/1.1 200 OK", REDACTED_USER_STATUS_FIXTURE),
            ("HTTP/1.1 200 OK", REDACTED_QUOTA_SUMMARY_FIXTURE),
        ])
        .await;
        let outcome =
            fetch_antigravity_from_origin(&client, "acct-1", &origin_ok, token, Some("2.38.0"))
                .await
                .unwrap();
        let reqs = server_ok.await.unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(reqs[0].starts_with(&format!("POST {GET_USER_STATUS_PATH}")));
        assert!(reqs[1].starts_with(&format!("POST {RETRIEVE_USER_QUOTA_SUMMARY_PATH}")));
        for req in &reqs {
            let req_lower = req.to_ascii_lowercase();
            assert!(req_lower.contains("connect-protocol-version: 1"));
            assert!(req_lower.contains(&format!("x-codeium-csrf-token: {token}")));
            assert!(!req_lower.contains("claimbankedquotareset"));
        }
        assert!(
            !reqs[1].contains("forceRefresh"),
            "RetrieveUserQuotaSummary must not pass forceRefresh"
        );
        assert_eq!(outcome.snapshot.windows.len(), 2);
        assert_eq!(outcome.snapshot.windows[0].window_id, "antigravity_gemini_5h");
        assert_eq!(
            outcome.snapshot.windows[1].window_id,
            "antigravity_gemini_weekly"
        );
        assert!((outcome.snapshot.peak_used_percent - 65.0).abs() < 1e-4);

        // 2. Summary RPC returns 501/unimplemented -> falls back cleanly to GetUserStatus pools
        let (origin_fb, server_fb) = serve_sequence(vec![
            ("HTTP/1.1 200 OK", REDACTED_USER_STATUS_FIXTURE),
            (
                "HTTP/1.1 501 Not Implemented",
                r#"{"code":"unimplemented","message":"method not implemented"}"#,
            ),
        ])
        .await;
        let fallback_outcome =
            fetch_antigravity_from_origin(&client, "acct-1", &origin_fb, token, Some("2.38.0"))
                .await
                .unwrap();
        let fb_reqs = server_fb.await.unwrap();
        assert_eq!(fb_reqs.len(), 2);
        assert_eq!(fallback_outcome.snapshot.windows.len(), 1);
        assert_eq!(
            fallback_outcome.snapshot.windows[0].window_id,
            "antigravity_gemini_pool_1"
        );

        // 3. 401 on GetUserStatus -> LocalUnauthorized with CSRF token redacted
        let (origin_401, server_401) = serve_sequence(vec![(
            "HTTP/1.1 401 Unauthorized",
            r#"{"code":"unauthenticated","message":"missing CSRF token"}"#,
        )])
        .await;
        let err =
            fetch_antigravity_from_origin(&client, "acct-1", &origin_401, token, Some("2.38.0"))
                .await
                .unwrap_err();
        server_401.await.unwrap();
        assert!(matches!(err, ProviderFetchError::LocalUnauthorized(_)));
        assert!(!format!("{err:?}").contains(token));
        assert!(!err.to_string().contains(token));
    }

    #[tokio::test]
    async fn summary_falls_back_only_when_the_rpc_is_missing() {
        let client = build_plain_loopback_client().unwrap();
        let fetch = |status_line: &'static str| {
            let client = client.clone();
            async move {
                let (origin, server) = serve_sequence(vec![
                    ("HTTP/1.1 200 OK", REDACTED_USER_STATUS_FIXTURE),
                    (status_line, "{}"),
                ])
                .await;
                let result =
                    fetch_antigravity_from_origin(&client, "acct-1", &origin, "tok", None).await;
                server.await.unwrap();
                result
            }
        };

        let missing = fetch("HTTP/1.1 404 Not Found").await.unwrap();
        assert_eq!(missing.snapshot.windows[0].window_id, "antigravity_gemini_pool_1");

        // Temporary failures keep the last 5h/weekly windows (stale) instead of replacing them.
        let unavailable = fetch("HTTP/1.1 503 Service Unavailable").await.unwrap_err();
        assert!(matches!(unavailable, ProviderFetchError::ServerError(503)));
        let throttled = fetch("HTTP/1.1 429 Too Many Requests").await.unwrap_err();
        assert!(matches!(
            throttled,
            ProviderFetchError::UnexpectedStatus { code: 429, .. }
        ));
    }

    #[test]
    fn is_agy_image_path_accepts_live_and_updater_renamed_binaries_in_gemini_bin_only() {
        let home = Path::new(r"C:\Users\tester");

        // Accepted: agy.exe, AGY.EXE, agy.exe.old.<hash>, and extended-length prefix
        assert!(is_agy_image_path(
            Path::new(r"C:\Users\tester\.gemini\bin\agy.exe"),
            home
        ));
        assert!(is_agy_image_path(
            Path::new(r"C:\Users\tester\.gemini\bin\AGY.EXE"),
            home
        ));
        assert!(is_agy_image_path(
            Path::new(r"C:\Users\tester\.gemini\bin\agy.exe.old.f382c105"),
            home
        ));
        assert!(is_agy_image_path(
            Path::new(r"\\?\C:\Users\tester\.gemini\bin\AGY.EXE.OLD.ab12cd34"),
            home
        ));

        // Rejected: other directories, other binaries, invalid extensions, empty suffix, parent traversal
        assert!(!is_agy_image_path(
            Path::new(r"C:\Users\other\.gemini\bin\agy.exe"),
            home
        ));
        assert!(!is_agy_image_path(
            Path::new(r"C:\Program Files\Antigravity\agy.exe"),
            home
        ));
        assert!(!is_agy_image_path(
            Path::new(r"C:\Users\tester\.gemini\bin\Antigravity IDE.exe"),
            home
        ));
        assert!(!is_agy_image_path(
            Path::new(r"C:\Users\tester\.gemini\bin\agy.exe.bak"),
            home
        ));
        assert!(!is_agy_image_path(
            Path::new(r"C:\Users\tester\.gemini\bin\agy.exe.old."),
            home
        ));
        assert!(!is_agy_image_path(
            Path::new(r"C:\Users\tester\.gemini\bin\..\other\agy.exe"),
            home
        ));
    }

    #[tokio::test]
    async fn https_fallback_connect_error_does_not_overwrite_specific_http_error() {
        let (origin_401, server_401) = serve_sequence(vec![(
            "HTTP/1.1 401 Unauthorized",
            r#"{"code":"unauthenticated","message":"missing CSRF token"}"#,
        )])
        .await;
        let http_port: u16 = origin_401
            .rsplit(':')
            .next()
            .unwrap()
            .parse()
            .unwrap();

        // Bind and immediately drop a loopback listener to obtain an unused port that refuses connections.
        let unused_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed_https_port = unused_listener.local_addr().unwrap().port();
        drop(unused_listener);

        let hubs = vec![HubConnectionInfo {
            pid: 9999,
            http_port: Some(http_port),
            https_port: Some(closed_https_port),
            ls_version: Some("2.38.0".to_string()),
            csrf_token: "test-csrf-token-redacted".to_string(),
            modified_at: None,
            file_name: "hub_test.json".to_string(),
        }];

        let err = fetch_antigravity_quota_from_hubs("acct-1", &hubs)
            .await
            .unwrap_err();
        server_401.await.unwrap();
        assert!(
            matches!(err, ProviderFetchError::LocalUnauthorized(_)),
            "expected HTTP 401 LocalUnauthorized to win over HTTPS connect failure, got {err:?}"
        );
    }

    #[tokio::test]
    async fn no_live_hub_returns_source_not_running_never_auth_expired() {
        let dir = tempdir().unwrap();
        let err = fetch_antigravity_quota_from_home("acct-1", dir.path())
            .await
            .unwrap_err();
        match err {
            ProviderFetchError::SourceNotRunning(msg) => {
                assert_eq!(msg, ANTIGRAVITY_NOT_RUNNING_HINT);
            }
            other => panic!("expected SourceNotRunning, got {other:?}"),
        }
    }

    #[tokio::test]
    #[ignore = "reads live local Antigravity hub file; run only with explicit user permission"]
    async fn live_local_antigravity_get_user_status_smoke() {
        let home = std::env::var("USERPROFILE").expect("USERPROFILE env var");
        let outcome = fetch_antigravity_quota_from_home("live-check", Path::new(&home))
            .await
            .expect("live GetUserStatus failed");
        println!(
            "lsVersion={:?}, plan={:?}, gemini_windows={}",
            outcome.ls_version,
            outcome.discovered_plan_label,
            outcome.snapshot.windows.len()
        );
        for w in &outcome.snapshot.windows {
            println!(
                "  window={} used={:.1}% rem={:.1}% resets_at={:?}",
                w.label, w.used_percent, w.remaining_percent, w.resets_at
            );
        }
    }
}
