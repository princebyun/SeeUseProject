//! Shared test fixtures and loopback HTTP fakes across Rust unit tests (P9 / C11).

use crate::models::{AuthMethod, AuthStatus, ProviderAccount, ProviderType};
use crate::tokens::parser::{TokenScanIndex, TOKEN_INDEX_FILENAME};
use chrono::{Local, TimeZone};
use std::fs;
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub fn sample_account(
    account_id: &str,
    provider: ProviderType,
    alias: &str,
    auth_method: AuthMethod,
) -> ProviderAccount {
    let (plan_label, monthly_usd) = match provider {
        ProviderType::Claude => (Some("Claude Max (5x)".to_string()), 100.0),
        ProviderType::Gemini => (Some("Google AI Pro".to_string()), 19.99),
    };
    ProviderAccount {
        account_id: account_id.to_string(),
        provider,
        alias: alias.to_string(),
        email_or_identifier: None,
        organization_id: None,
        auth_method,
        plan_label,
        monthly_subscription_usd: monthly_usd,
        plan_customized: false,
        enabled: true,
        auth_status: AuthStatus::Active,
        created_at: "2026-12-07T03:00:00Z".to_string(),
        last_success_at: None,
        backoff_until: None,
    }
}

pub fn write_claude_creds(
    home: &Path,
    access_token: &str,
    expires_at_ms: i64,
    subscription_type: Option<&str>,
    rate_limit_tier: Option<&str>,
) {
    let claude_dir = home.join(".claude");
    fs::create_dir_all(&claude_dir).unwrap();
    let payload = serde_json::json!({
        "claudeAiOauth": {
            "accessToken": access_token,
            "refreshToken": "mock-claude-refresh-token",
            "expiresAt": expires_at_ms,
            "subscriptionType": subscription_type,
            "rateLimitTier": rate_limit_tier,
        }
    });
    fs::write(
        claude_dir.join(".credentials.json"),
        serde_json::to_string_pretty(&payload).unwrap(),
    )
    .unwrap();
}

pub fn write_gemini_creds(home: &Path, access_token: &str, expiry_date_ms: i64) {
    let gemini_dir = home.join(".gemini");
    fs::create_dir_all(&gemini_dir).unwrap();
    let payload = serde_json::json!({
        "access_token": access_token,
        "refresh_token": "mock-gemini-refresh-token",
        "expiry_date": expiry_date_ms,
    });
    fs::write(
        gemini_dir.join("oauth_creds.json"),
        serde_json::to_string_pretty(&payload).unwrap(),
    )
    .unwrap();
}

pub fn request_complete(raw: &[u8]) -> bool {
    let Some(head_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&raw[..head_end]).to_ascii_lowercase();
    let content_length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    raw.len() >= head_end + 4 + content_length
}

/// Starts a loopback HTTP server serving `responses` sequentially on `http://127.0.0.1:<port>`
/// and returns `(origin, join_handle_of_captured_raw_requests)`.
pub async fn serve_sequence(
    responses: Vec<(&'static str, &'static str)>,
) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let handle = tokio::spawn(async move {
        let mut captured = Vec::new();
        for (status_line, body) in responses {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if request_complete(&raw) {
                    break;
                }
            }
            let response = format!(
                "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            captured.push(String::from_utf8_lossy(&raw).into_owned());
        }
        captured
    });
    (origin, handle)
}

/// Starts a single-request loopback HTTP server returning `(http://127.0.0.1:<port><path>, join_handle)`.
pub async fn serve_once(
    path: &str,
    status_line: &'static str,
    body: &'static str,
) -> (String, tokio::task::JoinHandle<String>) {
    let (origin, handle) = serve_sequence(vec![(status_line, body)]).await;
    let url = format!("{origin}{path}");
    let single = tokio::spawn(async move {
        handle
            .await
            .unwrap()
            .into_iter()
            .next()
            .unwrap_or_default()
    });
    (url, single)
}

pub fn local_iso(year: i32, month: u32, day: u32, hour: u32, min: u32) -> String {
    Local
        .with_ymd_and_hms(year, month, day, hour, min, 0)
        .single()
        .unwrap()
        .to_rfc3339()
}

pub fn claude_assistant_jsonl_line(
    timestamp_iso: &str,
    msg_id: &str,
    model: &str,
    input: u64,
    output: u64,
    cache_write: u64,
    cache_read: u64,
) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{timestamp_iso}","message":{{"id":"{msg_id}","model":"{model}","usage":{{"input_tokens":{input},"output_tokens":{output},"cache_creation_input_tokens":{cache_write},"cache_read_input_tokens":{cache_read}}}}}}}"#
    )
}

#[allow(clippy::too_many_arguments)]
pub fn gemini_chat_json(
    msg_id: &str,
    timestamp_iso: &str,
    model: &str,
    input: u64,
    output: u64,
    cached: u64,
    thoughts: u64,
    tool: u64,
    total: u64,
) -> String {
    format!(
        r#"{{
          "messages": [
            {{
              "id": "{msg_id}",
              "type": "gemini",
              "timestamp": "{timestamp_iso}",
              "model": "{model}",
              "tokens": {{
                "input": {input},
                "output": {output},
                "cached": {cached},
                "thoughts": {thoughts},
                "tool": {tool},
                "total": {total}
              }}
            }}
          ]
        }}"#
    )
}

pub fn read_token_index(cache_dir: &Path) -> TokenScanIndex {
    let raw = fs::read_to_string(cache_dir.join(TOKEN_INDEX_FILENAME)).expect("index exists");
    serde_json::from_str(&raw).expect("valid index JSON")
}
