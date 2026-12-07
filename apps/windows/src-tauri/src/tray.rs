use crate::models::{PersistedState, QuotaDisplayMode};
use crate::providers::scheduler::QuotaScheduler;
use crate::storage::AppStorage;
use crate::vault::CredentialVault;
use crate::widget::{
    show_and_focus_dashboard, toggle_click_through_state, toggle_widget_visibility,
};
use std::sync::Arc;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter};

pub const TRAY_ID: &str = "usagepulse-tray";
const ICON_SIZE: usize = 32;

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
    if used_percent >= 85.0 {
        [239, 68, 68, 255] // Critical Red (#EF4444)
    } else if used_percent >= 70.0 {
        [245, 158, 11, 255] // Warning Amber (#F59E0B)
    } else {
        [16, 185, 129, 255] // Normal Emerald (#10B981)
    }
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

    // Draw rounded squircle background
    for y in 1..(ICON_SIZE - 1) {
        for x in 1..(ICON_SIZE - 1) {
            let corner = (x <= 2 && y <= 2)
                || (x >= ICON_SIZE - 3 && y <= 2)
                || (x <= 2 && y >= ICON_SIZE - 3)
                || (x >= ICON_SIZE - 3 && y >= ICON_SIZE - 3);
            if !corner {
                set_px(&mut buf, x, y, bg);
            }
        }
    }

    let (accent, text_str, bar_ratio) = match used_percent {
        Some(used) => {
            let clamped_used = used.clamp(0.0, 100.0);
            let display_num = match display_mode {
                QuotaDisplayMode::Used => clamped_used.round() as u32,
                QuotaDisplayMode::Remaining => (100.0 - clamped_used).clamp(0.0, 100.0).round() as u32,
            };
            let fill_ratio = match display_mode {
                QuotaDisplayMode::Used => clamped_used / 100.0,
                QuotaDisplayMode::Remaining => (100.0 - clamped_used).clamp(0.0, 100.0) / 100.0,
            };
            (
                threshold_rgba(clamped_used),
                display_num.to_string(),
                fill_ratio,
            )
        }
        None => ([148, 163, 184, 255], "--".to_string(), 0.0),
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

    let fg = if used_percent.unwrap_or(0.0) >= 70.0 {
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

pub fn compute_peak_used_across_accounts(state: &PersistedState) -> Option<f64> {
    let mut found = false;
    let mut max_used = 0.0_f64;
    for acct in state.accounts.iter().filter(|a| a.enabled) {
        if let Some(snap) = state.snapshots.get(&acct.account_id) {
            if !snap.windows.is_empty() {
                found = true;
                max_used = max_used.max(snap.peak_used_percent);
            }
        }
    }
    if found {
        Some(max_used)
    } else {
        None
    }
}

pub fn refresh_tray_from_state(app: &AppHandle, state: &PersistedState) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let peak = compute_peak_used_across_accounts(state);
    let rgba = render_tray_badge_rgba(peak, state.settings.quota_display_mode);
    let icon = Image::new_owned(rgba, ICON_SIZE as u32, ICON_SIZE as u32);
    let _ = tray.set_icon(Some(icon));

    let tooltip = match peak {
        Some(p) => match state.settings.quota_display_mode {
            QuotaDisplayMode::Used => format!("UsagePulse — 최고 사용률 {:.0}%", p),
            QuotaDisplayMode::Remaining => {
                format!("UsagePulse — 최소 잔여율 {:.0}%", (100.0 - p).max(0.0))
            }
        },
        None => "UsagePulse — AI Quota & Token Monitor".to_string(),
    };
    let _ = tray.set_tooltip(Some(tooltip));
}

pub fn setup_system_tray(
    app: &AppHandle,
    storage: Arc<AppStorage>,
    vault: Arc<dyn CredentialVault>,
    scheduler: Arc<QuotaScheduler>,
) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "open_dashboard", "대시보드 열기", true, None::<&str>)?;
    let widget_item = MenuItem::with_id(
        app,
        "toggle_widget",
        "플로팅 위젯 표시 / 숨기기",
        true,
        None::<&str>,
    )?;
    let click_through_item = MenuItem::with_id(
        app,
        "toggle_click_through",
        "마우스 클릭 투과 잠금 전환 (Ctrl+Shift+U)",
        true,
        None::<&str>,
    )?;
    let refresh_item = MenuItem::with_id(app, "refresh_now", "지금 새로고침", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "UsagePulse 종료", true, None::<&str>)?;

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

    let initial_state = storage.get_state_snapshot();
    let initial_peak = compute_peak_used_across_accounts(&initial_state);
    let initial_rgba =
        render_tray_badge_rgba(initial_peak, initial_state.settings.quota_display_mode);
    let initial_icon = Image::new_owned(initial_rgba, ICON_SIZE as u32, ICON_SIZE as u32);

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(initial_icon)
        .tooltip("UsagePulse — AI Quota & Token Monitor")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app_handle, event| match event.id().as_ref() {
            "open_dashboard" => {
                show_and_focus_dashboard(app_handle);
            }
            "toggle_widget" => {
                toggle_widget_visibility(app_handle);
            }
            "toggle_click_through" => {
                let _ = toggle_click_through_state(app_handle, storage.as_ref());
            }
            "refresh_now" => {
                let app_clone = app_handle.clone();
                let st = Arc::clone(&storage);
                let vt = Arc::clone(&vault);
                let sc = Arc::clone(&scheduler);
                tauri::async_runtime::spawn(async move {
                    sc.poll_all_due(true, st.as_ref(), vt.as_ref()).await;
                    let snapshot_state = st.get_state_snapshot();
                    refresh_tray_from_state(&app_clone, &snapshot_state);
                    let _ = app_clone.emit("usagepulse://quotas-updated", &snapshot_state);
                });
            }
            "quit" => {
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
}
