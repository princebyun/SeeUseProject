use crate::models::QuotaDisplayMode;
use crate::providers::clamp_pct;
use chrono::{DateTime, TimeZone};

pub const WARNING_THRESHOLD_PERCENT: f64 = 70.0;
pub const CRITICAL_THRESHOLD_PERCENT: f64 = 85.0;
pub const DEFAULT_TRAY_TOOLTIP: &str = "UsagePulse — AI Quota & Token Monitor";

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
    let base = format_tray_tooltip(peak_used, mode);
    match last_refreshed {
        Some(label) => format!("{base}\n마지막 갱신 {label}"),
        None => base,
    }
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
}
