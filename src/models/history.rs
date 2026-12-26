use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::collection::RequestDefinition;
use crate::models::http::{HttpMethod, HttpRequestData, HttpResponseData};

pub const MAX_HISTORY_ENTRIES: usize = 200;
pub const MAX_HISTORY_BODY_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistorySummary {
    pub id: String,
    pub timestamp_ms: u64,
    pub method: HttpMethod,
    pub url: String,
    pub request_name: String,
    pub status: Option<u16>,
    pub status_text: Option<String>,
    pub duration_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub summary: HistorySummary,
    pub request_definition: RequestDefinition,
    pub resolved_request: HttpRequestData,
    pub response: Option<HttpResponseData>,
    pub body_truncated: bool,
}

pub fn now_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn format_timestamp_utc(timestamp_ms: u64) -> String {
    let total_secs = timestamp_ms / 1000;
    let secs_of_day = total_secs % 86_400;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;

    let days = (total_secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

fn truncate_utf8(text: &mut String, max_bytes: usize) {
    if text.len() <= max_bytes {
        return;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
}

impl HistoryEntry {
    pub fn from_execution(
        request_name: String,
        definition: RequestDefinition,
        resolved_request: HttpRequestData,
        response: Option<HttpResponseData>,
        error: Option<String>,
    ) -> Self {
        let mut body_truncated = false;
        let stored_response = response.map(|mut resp| {
            if resp.body_bytes.len() > MAX_HISTORY_BODY_BYTES
                || resp.body_text.len() > MAX_HISTORY_BODY_BYTES
            {
                body_truncated = true;
                resp.body_bytes.truncate(MAX_HISTORY_BODY_BYTES);
                truncate_utf8(&mut resp.body_text, MAX_HISTORY_BODY_BYTES);
            }
            resp
        });

        let summary = HistorySummary {
            id: Uuid::new_v4().to_string(),
            timestamp_ms: now_timestamp_ms(),
            method: resolved_request.method,
            url: resolved_request.url.clone(),
            request_name,
            status: stored_response.as_ref().map(|r| r.status),
            status_text: stored_response.as_ref().map(|r| r.status_text.clone()),
            duration_ms: stored_response.as_ref().map(|r| r.duration_ms),
            error,
        };

        Self {
            summary,
            request_definition: definition,
            resolved_request,
            response: stored_response,
            body_truncated,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::http::{HttpHeader, RequestBody};

    #[test]
    fn format_timestamp_utc_handles_epoch_and_known_date() {
        assert_eq!(format_timestamp_utc(0), "1970-01-01 00:00:00");
        assert_eq!(format_timestamp_utc(1_704_067_200_000), "2024-01-01 00:00:00");
        assert_eq!(format_timestamp_utc(1_709_164_799_000), "2024-02-28 23:59:59");
        assert_eq!(format_timestamp_utc(1_709_164_800_000), "2024-02-29 00:00:00");
    }

    #[test]
    fn from_execution_truncates_large_utf8_body_and_round_trips_json() {
        let large_text = "é".repeat(MAX_HISTORY_BODY_BYTES / 2 + 10);
        let resp = HttpResponseData {
            status: 201,
            status_text: "Created".to_string(),
            headers: vec![HttpHeader {
                name: "x-test".to_string(),
                value: "1".to_string(),
            }],
            body_bytes: large_text.as_bytes().to_vec(),
            body_text: large_text,
            duration_ms: 42,
            size_bytes: MAX_HISTORY_BODY_BYTES + 20,
        };
        let req = HttpRequestData {
            method: HttpMethod::Post,
            url: "https://example.com/items".to_string(),
            headers: Vec::new(),
            body: RequestBody::None,
        };
        let entry = HistoryEntry::from_execution(
            "Create Item".to_string(),
            RequestDefinition::default(),
            req,
            Some(resp),
            None,
        );

        assert!(entry.body_truncated);
        let stored = entry.response.as_ref().unwrap();
        assert!(stored.body_bytes.len() <= MAX_HISTORY_BODY_BYTES);
        assert!(stored.body_text.len() <= MAX_HISTORY_BODY_BYTES);

        let raw = serde_json::to_string(&entry).unwrap();
        let decoded: HistoryEntry = serde_json::from_str(&raw).unwrap();
        assert_eq!(decoded, entry);
    }
}
