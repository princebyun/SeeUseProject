use crate::events::poll_and_broadcast;
use crate::models::{
    AccountQuotaSnapshot, AuthStatus, PersistedState, ProviderAccount, QuotaDisplayMode,
    QuotaWindow, WindowKind,
};
use crate::quota_display::{
    evaluate_threshold, format_short_local_time, format_tray_tooltip_breakdown,
    resolve_display_percent, TrayAccountSummary,
};
use chrono::{DateTime, Local, Utc};
use crate::widget::{
    show_and_focus_dashboard, toggle_click_through_state, toggle_widget_visibility,
};
use crate::AppServices;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

pub const TRAY_ID: &str = "usagepulse-tray";
const ICON_SIZE: usize = 32;
const MENU_OPEN_DASHBOARD: &str = "open_dashboard";
const MENU_TOGGLE_WIDGET: &str = "toggle_widget";
const MENU_TOGGLE_CLICK_THROUGH: &str = "toggle_click_through";
const MENU_REFRESH_NOW: &str = "refresh_now";
const MENU_QUIT: &str = "quit";

/// 5x7 pixel bitmap font for digits '0'-'9' and '-'
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        _ => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
    }
}

pub fn threshold_rgba(used_percent: f64) -> [u8; 4] {
    evaluate_threshold(used_percent).rgba()
}

fn set_px(buf: &mut [u8], x: usize, y: usize, color: [u8; 4]) {
    if x < ICON_SIZE && y < ICON_SIZE {
        let idx = (y * ICON_SIZE + x) * 4;
        buf[idx..idx + 4].copy_from_slice(&color);
    }
}

/// Renders a 32x32 RGBA tray badge displaying the integer percentage (`0..=100` or `--`)
/// with a bottom progress gauge colored strictly by `used_percent` (70%/85% thresholds).
pub fn render_tray_badge_rgba(used_percent: Option<f64>, display_mode: QuotaDisplayMode) -> Vec<u8> {
    let mut buf = vec![0u8; ICON_SIZE * ICON_SIZE * 4];
    let bg = [15, 23, 42, 245]; // #0F172A
    let track = [30, 41, 59, 255]; // #1E293B

    // Draw rounded squircle background: a pixel near two edges is a corner.
    let near_edge = |v: usize| v <= 2 || v >= ICON_SIZE - 3;
    for y in 1..(ICON_SIZE - 1) {
        for x in 1..(ICON_SIZE - 1) {
            if !(near_edge(x) && near_edge(y)) {
                set_px(&mut buf, x, y, bg);
            }
        }
    }

    let (accent, text_str, bar_ratio, is_elevated) = match used_percent {
        Some(used) => {
            let dp = resolve_display_percent(used, display_mode);
            (
                dp.threshold.rgba(),
                dp.rounded.to_string(),
                dp.fill_ratio,
                dp.threshold.is_elevated(),
            )
        }
        None => ([148, 163, 184, 255], "--".to_string(), 0.0, false),
    };

    // Draw bottom progress bar (rows 26..=29)
    let bar_left = 3usize;
    let bar_right = ICON_SIZE - 3;
    let bar_width = bar_right - bar_left;
    let filled_w = ((bar_width as f64) * bar_ratio).round() as usize;

    for y in 26..=29 {
        for x in bar_left..bar_right {
            let c = if x - bar_left < filled_w { accent } else { track };
            set_px(&mut buf, x, y, c);
        }
    }

    // Draw digits centered above the progress bar
    let chars: Vec<char> = text_str.chars().collect();
    let scale = if chars.len() >= 3 { 1usize } else { 2usize };
    let glyph_w = 5 * scale;
    let glyph_h = 7 * scale;
    let spacing = if scale == 2 { 2usize } else { 1usize };
    let total_w = chars.len() * glyph_w + chars.len().saturating_sub(1) * spacing;
    let start_x = ICON_SIZE.saturating_sub(total_w) / 2;
    let start_y = (25usize.saturating_sub(glyph_h)) / 2 + 1;

    let fg = if is_elevated {
        accent
    } else {
        [248, 250, 252, 255]
    };

    for (i, ch) in chars.into_iter().enumerate() {
        let rows = glyph_5x7(ch);
        let gx = start_x + i * (glyph_w + spacing);
        for (ry, row_bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (row_bits >> (4 - rx)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            set_px(&mut buf, gx + rx * scale + sx, start_y + ry * scale + sy, fg);
                        }
                    }
                }
            }
        }
    }

    buf
}

/// True when `account`/`snapshot` is stale AND `window.resets_at` is strictly earlier than `now`
/// (`UI_DATA_SPEC.md` §3.4 / XC-3).
pub fn is_window_stale_past_reset(
    account: &ProviderAccount,
    snapshot: &AccountQuotaSnapshot,
    window: &QuotaWindow,
    now: DateTime<Utc>,
) -> bool {
    let is_stale = snapshot.is_stale || account.auth_status != AuthStatus::Active;
    if !is_stale {
        return false;
    }
    window
        .resets_at
        .as_deref()
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|dt| dt.with_timezone(&Utc) < now)
        .unwrap_or(false)
}

/// Effective peak used% for one account excluding obsolete stale-past-reset windows (§3.4 / XC-3).
pub fn effective_peak_used_for_account(
    account: &ProviderAccount,
    snapshot: &AccountQuotaSnapshot,
    now: DateTime<Utc>,
) -> Option<f64> {
    if snapshot.windows.is_empty() {
        return None;
    }
    snapshot
        .windows
        .iter()
        .filter(|w| w.window_kind.counts_toward_peak())
        .filter(|w| !is_window_stale_past_reset(account, snapshot, w, now))
        .map(|w| w.used_percent)
        .reduce(f64::max)
}

pub fn compute_peak_used_across_accounts_at(
    state: &PersistedState,
    now: DateTime<Utc>,
) -> Option<f64> {
    state
        .accounts
        .iter()
        .filter(|a| a.enabled)
        .filter_map(|acct| {
            let snap = state.snapshots.get(&acct.account_id)?;
            effective_peak_used_for_account(acct, snap, now)
        })
        .reduce(f64::max)
}

pub fn compute_peak_used_across_accounts(state: &PersistedState) -> Option<f64> {
    compute_peak_used_across_accounts_at(state, Utc::now())
}

/// Most recent successful `fetchedAt` across enabled accounts (T13.3, `UI_DATA_SPEC.md` §7.1).
/// Skips never-succeeded `stale_empty` snapshots (RS-2).
pub fn latest_fetched_at(state: &PersistedState) -> Option<DateTime<Utc>> {
    state
        .accounts
        .iter()
        .filter(|a| a.enabled)
        .filter_map(|a| state.snapshots.get(&a.account_id))
        .filter(|snap| snap.has_successful_fetch())
        .filter_map(|snap| DateTime::parse_from_rfc3339(&snap.fetched_at).ok())
        .map(|dt| dt.with_timezone(&Utc))
        .max()
}

/// Collects per-account `5h`/`7d` breakdown entries for the tray tooltip, honoring §3.4
/// stale-past-reset exclusion (T19.4).
pub fn collect_tray_account_summaries(
    state: &PersistedState,
    now: DateTime<Utc>,
) -> Vec<TrayAccountSummary> {
    state
        .accounts
        .iter()
        .filter(|a| a.enabled)
        .filter_map(|acct| {
            let snap = state.snapshots.get(&acct.account_id)?;
            let primary: Vec<&QuotaWindow> = snap
                .windows
                .iter()
                .filter(|w| w.window_kind.counts_toward_peak())
                .collect();
            if primary.is_empty() {
                return None;
            }
            let active: Vec<&QuotaWindow> = primary
                .iter()
                .copied()
                .filter(|w| !is_window_stale_past_reset(acct, snap, w, now))
                .collect();

            let mut selected: Vec<(String, f64)> = Vec::new();
            if let Some(w5h) = active.iter().find(|w| w.window_kind == WindowKind::Rolling5h) {
                selected.push((w5h.short_label.clone(), w5h.used_percent));
            }
            if let Some(w7d) = active.iter().find(|w| {
                w.window_kind == WindowKind::Weekly7d
                    && (w.model_tag.is_none()
                        || w.window_id == "seven_day"
                        || w.window_id == "antigravity_gemini_weekly")
            }) {
                selected.push((w7d.short_label.clone(), w7d.used_percent));
            }
            if selected.is_empty() {
                for w in active.iter().take(2) {
                    selected.push((w.short_label.clone(), w.used_percent));
                }
            }

            let is_stale = snap.is_stale || acct.auth_status != AuthStatus::Active;
            Some(TrayAccountSummary {
                alias: acct.alias.clone(),
                all_stale_past_reset: is_stale && selected.is_empty(),
                windows: selected,
            })
        })
        .collect()
}

fn build_tray_icon_and_tooltip(state: &PersistedState) -> (Image<'static>, String) {
    let now_utc = Utc::now();
    let peak = compute_peak_used_across_accounts_at(state, now_utc);
    let mode = state.settings.quota_display_mode;
    let rgba = render_tray_badge_rgba(peak, mode);
    let icon = Image::new_owned(rgba, ICON_SIZE as u32, ICON_SIZE as u32);
    let last_refreshed = latest_fetched_at(state)
        .map(|dt| format_short_local_time(&dt.with_timezone(&Local), &Local::now()));
    let summaries = collect_tray_account_summaries(state, now_utc);
    let tooltip = format_tray_tooltip_breakdown(peak, mode, &summaries, last_refreshed.as_deref());
    (icon, tooltip)
}

pub fn refresh_tray_from_state(app: &AppHandle, state: &PersistedState) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let (icon, tooltip) = build_tray_icon_and_tooltip(state);
    let _ = tray.set_icon(Some(icon));
    let _ = tray.set_tooltip(Some(tooltip));
}

pub fn setup_system_tray(app: &AppHandle) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, MENU_OPEN_DASHBOARD, "대시보드 열기", true, None::<&str>)?;
    let widget_item = MenuItem::with_id(
        app,
        MENU_TOGGLE_WIDGET,
        "플로팅 위젯 표시 / 숨기기",
        true,
        None::<&str>,
    )?;
    let click_through_item = MenuItem::with_id(
        app,
        MENU_TOGGLE_CLICK_THROUGH,
        "위치 잠금 전환 (Ctrl+Shift+U)",
        true,
        None::<&str>,
    )?;
    let refresh_item = MenuItem::with_id(app, MENU_REFRESH_NOW, "지금 새로고침", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "UsagePulse 종료", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &open_item,
            &widget_item,
            &click_through_item,
            &refresh_item,
            &sep,
            &quit_item,
        ],
    )?;

    let initial_state = app.state::<AppServices>().storage.get_state_snapshot();
    let (initial_icon, initial_tooltip) = build_tray_icon_and_tooltip(&initial_state);

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(initial_icon)
        .tooltip(initial_tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app_handle, event| match event.id().as_ref() {
            MENU_OPEN_DASHBOARD => {
                show_and_focus_dashboard(app_handle);
            }
            MENU_TOGGLE_WIDGET => {
                let svc = app_handle.state::<AppServices>();
                toggle_widget_visibility(app_handle, svc.storage.as_ref());
            }
            MENU_TOGGLE_CLICK_THROUGH => {
                let svc = app_handle.state::<AppServices>();
                let _ = toggle_click_through_state(app_handle, svc.storage.as_ref());
            }
            MENU_REFRESH_NOW => {
                let app_clone = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = poll_and_broadcast(&app_clone, true, false).await;
                });
            }
            MENU_QUIT => {
                app_handle.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_and_focus_dashboard(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AccountQuotaSnapshot, AuthMethod, ProviderType};
    use crate::test_support::sample_account;

    #[test]
    fn latest_fetched_at_picks_newest_enabled_snapshot() {
        let mut state = PersistedState::default();
        let a = sample_account("a", ProviderType::Claude, "A", AuthMethod::WebSession);
        let b = sample_account("b", ProviderType::Gemini, "B", AuthMethod::AntigravityLocal);
        let mut c = sample_account("c", ProviderType::Claude, "C", AuthMethod::CliOauth);
        c.enabled = false;
        state.accounts = vec![a, b, c];
        assert_eq!(latest_fetched_at(&state), None);

        for (id, provider, at) in [
            ("a", ProviderType::Claude, "2026-12-07T05:30:00Z"),
            ("b", ProviderType::Gemini, "2026-12-07T05:47:00+00:00"),
            ("c", ProviderType::Claude, "2026-12-07T05:59:00Z"), // disabled: ignored
        ] {
            state.snapshots.insert(
                id.to_string(),
                AccountQuotaSnapshot::fresh(id, provider, at, Vec::new()),
            );
        }
        assert_eq!(
            latest_fetched_at(&state).map(|dt| dt.to_rfc3339()),
            Some("2026-12-07T05:47:00+00:00".to_string())
        );

        // Stale-empty snapshots (both empty fetched_at and legacy stamped ones) must be ignored (RS-2).
        let mut stale_only = PersistedState {
            accounts: vec![sample_account("s1", ProviderType::Claude, "S1", AuthMethod::WebSession)],
            ..Default::default()
        };
        stale_only.snapshots.insert(
            "s1".to_string(),
            AccountQuotaSnapshot::stale_empty("s1", ProviderType::Claude, "err".to_string()),
        );
        assert_eq!(latest_fetched_at(&stale_only), None);
        stale_only.snapshots.get_mut("s1").unwrap().fetched_at = "2026-12-10T05:00:00Z".to_string();
        assert_eq!(latest_fetched_at(&stale_only), None);
    }

    #[test]
    fn renders_valid_32x32_rgba_tray_icon_and_respects_70_85_thresholds() {
        assert_eq!(threshold_rgba(45.0), [16, 185, 129, 255]);
        assert_eq!(threshold_rgba(70.0), [245, 158, 11, 255]);
        assert_eq!(threshold_rgba(85.0), [239, 68, 68, 255]);

        let icon_normal = render_tray_badge_rgba(Some(42.0), QuotaDisplayMode::Used);
        assert_eq!(icon_normal.len(), 32 * 32 * 4);
        // Ensure foreground digits drew bright pixels
        assert!(icon_normal.chunks_exact(4).any(|px| px[0] > 240 && px[3] == 255));

        let icon_crit_rem = render_tray_badge_rgba(Some(91.0), QuotaDisplayMode::Remaining);
        assert_eq!(icon_crit_rem.len(), 32 * 32 * 4);
        // Even in Remaining mode ("9"), 91% used must draw Critical Red [239, 68, 68, 255]!
        assert!(icon_crit_rem
            .chunks_exact(4)
            .any(|px| px == [239, 68, 68, 255]));
    }

    #[test]
    fn tray_peak_excludes_stale_past_reset_windows_per_spec_3_4() {
        use crate::models::WindowKind;

        let now = DateTime::parse_from_rfc3339("2026-12-10T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut acct = sample_account("c1", ProviderType::Claude, "Personal", AuthMethod::WebSession);
        acct.auth_status = AuthStatus::RateLimited;

        let mut state = PersistedState {
            accounts: vec![acct],
            ..Default::default()
        };
        state.snapshots.insert(
            "c1".to_string(),
            AccountQuotaSnapshot {
                account_id: "c1".to_string(),
                provider: ProviderType::Claude,
                fetched_at: "2026-12-10T04:00:00Z".to_string(),
                windows: vec![
                    QuotaWindow::from_used_percent(
                        "five_hour",
                        "5h 세션",
                        "5h",
                        WindowKind::Rolling5h,
                        95.0,
                        Some("2026-12-10T08:00:00Z".to_string()), // Past while stale!
                        None,
                    ),
                    QuotaWindow::from_used_percent(
                        "seven_day",
                        "7d 전체",
                        "7d",
                        WindowKind::Weekly7d,
                        35.0,
                        Some("2026-12-14T08:00:00Z".to_string()), // Still active
                        None,
                    ),
                ],
                peak_used_percent: 95.0,
                is_stale: true,
                error_message: Some("rate limited".to_string()),
            },
        );

        // Stale past-reset 95% 5h window is ignored -> effective tray peak is 35%.
        assert_eq!(compute_peak_used_across_accounts_at(&state, now), Some(35.0));
        let partial_summaries = collect_tray_account_summaries(&state, now);
        assert_eq!(partial_summaries.len(), 1);
        assert_eq!(partial_summaries[0].windows, vec![("7d".to_string(), 35.0)]);
        assert!(!partial_summaries[0].all_stale_past_reset);

        // If ALL primary windows are stale past reset -> tray peak is None ("--") and summary flags `리셋 지남`.
        state.snapshots.get_mut("c1").unwrap().windows[1].resets_at =
            Some("2026-12-10T09:00:00Z".to_string());
        assert_eq!(compute_peak_used_across_accounts_at(&state, now), None);
        let stale_summaries = collect_tray_account_summaries(&state, now);
        assert_eq!(stale_summaries.len(), 1);
        assert!(stale_summaries[0].windows.is_empty());
        assert!(stale_summaries[0].all_stale_past_reset);
    }
}
