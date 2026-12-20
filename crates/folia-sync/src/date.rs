use chrono::{DateTime, NaiveDate, TimeZone, Utc};

/// Milliseconds for the ISO forms Folia itself writes (`YYYY-MM-DD` and RFC3339).
///
/// JavaScript `Date.parse` accepts a larger implementation-defined grammar. The sync records this
/// crate consumes are produced as ISO strings, so the port validates those forms rather than
/// embedding a JavaScript date parser.
pub(crate) fn parse_js_date_ms(value: &str) -> Option<i64> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Some(parsed.timestamp_millis());
    }
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()?;
    let midnight = date.and_hms_opt(0, 0, 0)?;
    Some(Utc.from_utc_datetime(&midnight).timestamp_millis())
}

pub(crate) fn is_iso_date_string(value: &serde_json::Value) -> bool {
    value.as_str().is_some_and(|text| parse_js_date_ms(text).is_some())
}
