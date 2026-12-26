use crate::models::http::{HttpMethod, HttpResponseData};
use crate::models::script::ScriptRunReport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunnerItemStatus {
    Pending,
    Running,
    Passed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerItemResult {
    pub request_id: String,
    pub request_name: String,
    pub folder_path: Vec<String>,
    pub method: HttpMethod,
    pub url: String,
    pub status: RunnerItemStatus,
    pub http_status: Option<u16>,
    pub status_text: Option<String>,
    pub duration_ms: Option<u64>,
    pub size_bytes: Option<usize>,
    pub error: Option<String>,
    pub response: Option<HttpResponseData>,
    pub script_report: ScriptRunReport,
}
