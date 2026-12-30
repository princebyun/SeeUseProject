//! Stable identity of a quota cycle.
//!
//! `api.anthropic.com` / `claude.ai` compute `resets_at` anew for every response, so the same reset
//! arrives as `15:00:00.147237`, `15:00:00.183375`, `14:59:59.943648`, … Comparing the raw strings
//! would see a new cycle on every poll (`UI_DATA_SPEC.md` §8.0, T22.9).

use chrono::{DateTime, DurationRound, SecondsFormat, TimeDelta, Utc};

/// Rounds an RFC 3339 reset time to the nearest minute in UTC (`2026-12-14T15:00:00Z`).
/// Text that is not a timestamp is returned unchanged.
pub fn normalize_reset_iso(raw: &str) -> String {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .and_then(|dt| {
            dt.with_timezone(&Utc)
                .duration_round(TimeDelta::minutes(1))
                .ok()
        })
        .map(|dt| dt.to_rfc3339_opts(SecondsFormat::Secs, true))
        .unwrap_or_else(|| raw.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Same vectors as Android `ResetTimeNormalizationTest`.
    #[test]
    fn rounds_to_the_nearest_minute_and_keeps_other_text() {
        for (raw, expected) in [
            ("2026-12-14T15:00:00.147237+00:00", "2026-12-14T15:00:00Z"),
            ("2026-12-14T14:59:59.943648+00:00", "2026-12-14T15:00:00Z"),
            ("2026-12-15T00:00:00+09:00", "2026-12-14T15:00:00Z"),
            ("2026-12-14T15:00:00Z", "2026-12-14T15:00:00Z"),
            ("2026-12-31T23:59:45Z", "2027-01-01T00:00:00Z"),
            ("soon", "soon"),
        ] {
            assert_eq!(normalize_reset_iso(raw), expected);
        }
    }
}
