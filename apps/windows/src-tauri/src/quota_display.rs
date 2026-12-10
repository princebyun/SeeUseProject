use crate::models::QuotaDisplayMode;
use crate::providers::clamp_pct;
use chrono::{DateTime, TimeZone};

pub const WARNING_THRESHOLD_PERCENT: f64 = 70.0;
pub const CRITICAL_THRESHOLD_PERCENT: f64 = 85.0;
pub const DEFAULT_TRAY_TOOLTIP: &str = "UsagePulse — AI Quota & Token Monitor";
/// Windows `NOTIFYICONDATAW.szTip` holds 128 UTF-16 code units including the NUL terminator.
pub const MAX_TRAY_TOOLTIP_UTF16_UNITS: usize = 127;
const MAX_ACCOUNT_ALIAS_UTF16_UNITS: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThresholdLevel {
    Normal,
    Warning,
    Critical,
}

impl ThresholdLevel {
    pub fn rgba(self) -> [u8; 4] {
        match self {
            ThresholdLevel::Normal => [16, 185, 129, 255],   // Emerald (#10B981)
            ThresholdLevel::Warning => [245, 158, 11, 255],  // Amber (#F59E0B)
            ThresholdLevel::Critical => [239, 68, 68, 255],  // Rose/Red (#EF4444)
        }
    }

    pub fn is_elevated(self) -> bool {
        matches!(self, ThresholdLevel::Warning | ThresholdLevel::Critical)
    }
}

/// Evaluates unified threshold strictly against `used_percent` per `UI_DATA_SPEC.md` §5:
/// `< 70.0` Normal, `70.0..85.0` Warning, `>= 85.0` Critical. Non-finite inputs clamp to `0.0`.
pub fn evaluate_threshold(used_percent: f64) -> ThresholdLevel {
    let used = clamp_pct(used_percent);
    if used >= CRITICAL_THRESHOLD_PERCENT {
        ThresholdLevel::Critical
    } else if used >= WARNING_THRESHOLD_PERCENT {
        ThresholdLevel::Warning
    } else {
        ThresholdLevel::Normal
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayPercent {
    pub clamped_used: f64,
    pub display_value: f64,
    /// Half-away-from-zero integer rounding matching JS `Math.round` (`UI_DATA_SPEC.md` §1.3).
    pub rounded: u32,
    pub fill_ratio: f64,
    pub threshold: ThresholdLevel,
}

/// Resolves display percentage, rounded integer, bar fill ratio, and threshold
/// (strictly anchored to `used_percent` even in `Remaining` mode).
pub fn resolve_display_percent(used_percent: f64, mode: QuotaDisplayMode) -> DisplayPercent {
    let clamped_used = clamp_pct(used_percent);
    let display_value = match mode {
        QuotaDisplayMode::Used => clamped_used,
        QuotaDisplayMode::Remaining => clamp_pct(100.0 - clamped_used),
    };
    DisplayPercent {
        clamped_used,
        display_value,
        rounded: display_value.round() as u32,
        fill_ratio: display_value / 100.0,
        threshold: evaluate_threshold(clamped_used),
    }
}

/// Formats tray tooltip using the exact same `resolve_display_percent` integer rounding as the tray icon
/// (fixes B6 where `{:.0}` round-half-even disagreed with `round()` at `x.5%`).
pub fn format_tray_tooltip(peak_used: Option<f64>, mode: QuotaDisplayMode) -> String {
    match peak_used {
        Some(p) => {
            let dp = resolve_display_percent(p, mode);
            match mode {
                QuotaDisplayMode::Used => format!("UsagePulse — 최고 사용률 {}%", dp.rounded),
                QuotaDisplayMode::Remaining => format!("UsagePulse — 최소 잔여율 {}%", dp.rounded),
            }
        }
        None => DEFAULT_TRAY_TOOLTIP.to_string(),
    }
}

/// `UI_DATA_SPEC.md` §7.1 / §3.4 short local time: `HH:MM` on the same local day as `now`,
/// otherwise `MM/DD HH:MM`.
pub fn format_short_local_time<Tz: TimeZone>(target: &DateTime<Tz>, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    if target.date_naive() == now.date_naive() {
        target.format("%H:%M").to_string()
    } else {
        target.format("%m/%d %H:%M").to_string()
    }
}

/// Tray tooltip with an extra `마지막 갱신 HH:MM` line (T13.3, `UI_DATA_SPEC.md` §7.1) so hovering
/// the tray icon shows when quota data was last refreshed.
pub fn format_tray_tooltip_with_refresh(
    peak_used: Option<f64>,
    mode: QuotaDisplayMode,
    last_refreshed: Option<&str>,
) -> String {
    format_tray_tooltip_breakdown(peak_used, mode, &[], last_refreshed)
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrayAccountSummary {
    pub alias: String,
    /// Primary `(short_label, used_percent)` entries (typically `5h` and `7d`), already excluding
    /// stale-past-reset windows per `UI_DATA_SPEC.md` §3.4.
    pub windows: Vec<(String, f64)>,
    pub all_stale_past_reset: bool,
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Truncates `text` cleanly on Unicode scalar boundaries so `encode_utf16().count() <= max_units`,
/// appending `…` when truncated (T19.4).
pub fn truncate_utf16(text: &str, max_units: usize) -> String {
    if utf16_len(text) <= max_units {
        return text.to_string();
    }
    if max_units == 0 {
        return String::new();
    }
    let ellipsis = '…';
    let ellipsis_units = ellipsis.len_utf16();
    let budget = max_units.saturating_sub(ellipsis_units);
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let units = ch.len_utf16();
        if used + units > budget {
            break;
        }
        out.push(ch);
        used += units;
    }
    out.push(ellipsis);
    out
}

fn format_tray_account_line(entry: &TrayAccountSummary, mode: QuotaDisplayMode) -> Option<String> {
    let alias = truncate_utf16(entry.alias.trim(), MAX_ACCOUNT_ALIAS_UTF16_UNITS);
    if !entry.windows.is_empty() {
        let parts: Vec<String> = entry
            .windows
            .iter()
            .map(|(short, used)| {
                let dp = resolve_display_percent(*used, mode);
                format!("{short} {}%", dp.rounded)
            })
            .collect();
        return Some(format!("{alias}: {}", parts.join(" · ")));
    }
    if entry.all_stale_past_reset {
        return Some(format!("{alias}: 리셋 지남"));
    }
    None
}

/// Builds a multi-line Windows tray tooltip containing the peak summary header, per-account
/// `5h`/`7d` breakdown lines, and `마지막 갱신 HH:MM` footer, strictly capped at
/// `MAX_TRAY_TOOLTIP_UTF16_UNITS` (127 UTF-16 code units, T19.4).
pub fn format_tray_tooltip_breakdown(
    peak_used: Option<f64>,
    mode: QuotaDisplayMode,
    accounts: &[TrayAccountSummary],
    last_refreshed: Option<&str>,
) -> String {
    let header = format_tray_tooltip(peak_used, mode);
    let footer = last_refreshed.map(|label| format!("마지막 갱신 {label}"));

    let account_lines: Vec<String> = accounts
        .iter()
        .filter_map(|entry| format_tray_account_line(entry, mode))
        .collect();

    if account_lines.is_empty() {
        let base = match footer {
            Some(ref f) => format!("{header}\n{f}"),
            None => header,
        };
        return truncate_utf16(&base, MAX_TRAY_TOOLTIP_UTF16_UNITS);
    }

    let footer_cost = footer.as_ref().map(|f| 1 + utf16_len(f)).unwrap_or(0);
    let mut lines: Vec<String> = vec![header];
    let mut current_units = utf16_len(&lines[0]);

    for (idx, line) in account_lines.iter().enumerate() {
        let remaining_all_cost: usize = account_lines[idx..]
            .iter()
            .map(|l| 1 + utf16_len(l))
            .sum();
        if current_units + remaining_all_cost + footer_cost <= MAX_TRAY_TOOLTIP_UTF16_UNITS {
            for rem in &account_lines[idx..] {
                current_units += 1 + utf16_len(rem);
                lines.push(rem.clone());
            }
            break;
        }

        let remaining_after = account_lines.len() - idx - 1;
        let line_cost = 1 + utf16_len(line);
        let overflow_reserve = if remaining_after > 0 {
            1 + utf16_len(&format!("외 {remaining_after}개 계정"))
        } else {
            0
        };

        if current_units + line_cost + overflow_reserve + footer_cost
            <= MAX_TRAY_TOOLTIP_UTF16_UNITS
        {
            current_units += line_cost;
            lines.push(line.clone());
        } else {
            let skipped = account_lines.len() - idx;
            let more_line = format!("외 {skipped}개 계정");
            if current_units + 1 + utf16_len(&more_line) + footer_cost
                <= MAX_TRAY_TOOLTIP_UTF16_UNITS
            {
                lines.push(more_line);
            }
            break;
        }
    }

    if let Some(f) = footer {
        lines.push(f);
    }

    truncate_utf16(&lines.join("\n"), MAX_TRAY_TOOLTIP_UTF16_UNITS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    #[test]
    fn short_local_time_and_tray_refresh_line_follow_spec_7_1() {
        let kst = FixedOffset::east_opt(9 * 3600).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-12-07T14:48:00+09:00")
            .unwrap()
            .with_timezone(&kst);
        let same_day = DateTime::parse_from_rfc3339("2026-12-07T05:32:10Z")
            .unwrap()
            .with_timezone(&kst);
        let prev_day = DateTime::parse_from_rfc3339("2026-12-06T14:50:00Z")
            .unwrap()
            .with_timezone(&kst);
        assert_eq!(format_short_local_time(&same_day, &now), "14:32");
        assert_eq!(format_short_local_time(&prev_day, &now), "12/06 23:50");

        assert_eq!(
            format_tray_tooltip_with_refresh(Some(64.5), QuotaDisplayMode::Used, Some("14:32")),
            "UsagePulse — 최고 사용률 65%\n마지막 갱신 14:32"
        );
        assert_eq!(
            format_tray_tooltip_with_refresh(None, QuotaDisplayMode::Used, None),
            DEFAULT_TRAY_TOOLTIP
        );
    }

    #[test]
    fn threshold_vectors_match_ui_data_spec_section_6() {
        assert_eq!(evaluate_threshold(0.0), ThresholdLevel::Normal);
        assert_eq!(evaluate_threshold(69.9), ThresholdLevel::Normal);
        assert_eq!(evaluate_threshold(70.0), ThresholdLevel::Warning);
        assert_eq!(evaluate_threshold(84.9), ThresholdLevel::Warning);
        assert_eq!(evaluate_threshold(85.0), ThresholdLevel::Critical);
        assert_eq!(evaluate_threshold(100.0), ThresholdLevel::Critical);
        // Non-finite inputs safely resolve to 0% Normal
        assert_eq!(evaluate_threshold(f64::NAN), ThresholdLevel::Normal);
        assert_eq!(evaluate_threshold(f64::INFINITY), ThresholdLevel::Normal);
    }

    #[test]
    fn rounding_and_tooltip_agree_at_half_percent_ties_and_remaining_mode_keeps_used_threshold() {
        // B6 regression test: 64.5% -> 65%, 70.5% -> 71% (NOT round-half-even 64% / 70%)
        let p645 = resolve_display_percent(64.5, QuotaDisplayMode::Used);
        assert_eq!(p645.rounded, 65);
        assert_eq!(
            format_tray_tooltip(Some(64.5), QuotaDisplayMode::Used),
            "UsagePulse — 최고 사용률 65%"
        );

        let p705 = resolve_display_percent(70.5, QuotaDisplayMode::Used);
        assert_eq!(p705.rounded, 71);
        assert_eq!(p705.threshold, ThresholdLevel::Warning);
        assert_eq!(
            format_tray_tooltip(Some(70.5), QuotaDisplayMode::Used),
            "UsagePulse — 최고 사용률 71%"
        );

        // Remaining mode keeps Critical threshold anchored to usedPercent (88% used -> 12% rem, Critical)
        let rem88 = resolve_display_percent(88.0, QuotaDisplayMode::Remaining);
        assert_eq!(rem88.rounded, 12);
        assert_eq!(rem88.threshold, ThresholdLevel::Critical);
        assert_eq!(
            format_tray_tooltip(Some(88.0), QuotaDisplayMode::Remaining),
            "UsagePulse — 최소 잔여율 12%"
        );

        assert_eq!(
            format_tray_tooltip(None, QuotaDisplayMode::Used),
            DEFAULT_TRAY_TOOLTIP
        );
    }

    #[test]
    fn tray_tooltip_breakdown_formats_accounts_and_enforces_127_utf16_limit() {
        let accounts = vec![
            TrayAccountSummary {
                alias: "Personal".to_string(),
                windows: vec![("5h".to_string(), 62.4), ("7d".to_string(), 40.6)],
                all_stale_past_reset: false,
            },
            TrayAccountSummary {
                alias: "Antigravity".to_string(),
                windows: vec![("5h".to_string(), 35.0), ("7d".to_string(), 20.0)],
                all_stale_past_reset: false,
            },
        ];

        let tip_used = format_tray_tooltip_breakdown(
            Some(62.4),
            QuotaDisplayMode::Used,
            &accounts,
            Some("14:32"),
        );
        assert_eq!(
            tip_used,
            "UsagePulse — 최고 사용률 62%\nPersonal: 5h 62% · 7d 41%\nAntigravity: 5h 35% · 7d 20%\n마지막 갱신 14:32"
        );
        assert!(tip_used.encode_utf16().count() <= MAX_TRAY_TOOLTIP_UTF16_UNITS);

        // Remaining mode flips percentages while keeping structure intact.
        let tip_rem = format_tray_tooltip_breakdown(
            Some(62.4),
            QuotaDisplayMode::Remaining,
            &accounts[..1],
            Some("14:32"),
        );
        assert_eq!(
            tip_rem,
            "UsagePulse — 최소 잔여율 38%\nPersonal: 5h 38% · 7d 59%\n마지막 갱신 14:32"
        );

        // Many accounts with long Korean + surrogate-pair emoji names stay <= 127 UTF-16 units
        // and preserve the refresh footer + overflow summary.
        let many: Vec<TrayAccountSummary> = (1..=8)
            .map(|i| TrayAccountSummary {
                alias: format!("🚀 아주긴계정이름테스트_{i}"),
                windows: vec![("5h".to_string(), 55.0), ("7d".to_string(), 80.0)],
                all_stale_past_reset: false,
            })
            .collect();
        let bounded = format_tray_tooltip_breakdown(
            Some(80.0),
            QuotaDisplayMode::Used,
            &many,
            Some("12/10 14:32"),
        );
        assert!(
            bounded.encode_utf16().count() <= MAX_TRAY_TOOLTIP_UTF16_UNITS,
            "UTF-16 units exceeded 127: {} ({bounded})",
            bounded.encode_utf16().count()
        );
        assert!(bounded.contains("외 "));
        assert!(bounded.ends_with("마지막 갱신 12/10 14:32"));

        // Stale-past-reset account displays `리셋 지남` cleanly.
        let stale = vec![TrayAccountSummary {
            alias: "Work".to_string(),
            windows: Vec::new(),
            all_stale_past_reset: true,
        }];
        let stale_tip = format_tray_tooltip_breakdown(None, QuotaDisplayMode::Used, &stale, None);
        assert!(stale_tip.contains("Work: 리셋 지남"));
        assert!(stale_tip.encode_utf16().count() <= MAX_TRAY_TOOLTIP_UTF16_UNITS);
    }
}
