use gpui::{Context, EventEmitter, Task};

use crate::models::collection::{Collection, RequestDefinition};
use crate::models::http::{HttpRequestData, HttpResponseData};
use crate::models::runner::{RunnerItemResult, RunnerItemStatus};
use crate::models::script::{ScriptRunReport, VariableMutations};
use crate::models::variable::Variable;
use crate::services::http::HttpService;
use crate::services::{scripting, variables};

#[derive(Debug, Clone)]
pub enum RunnerEvent {
    StepCompleted {
        request_name: String,
        definition: RequestDefinition,
        resolved_request: HttpRequestData,
        response: Option<HttpResponseData>,
        error: Option<String>,
    },
    VariablesMutated {
        collection_id: String,
        mutations: VariableMutations,
    },
}

impl EventEmitter<RunnerEvent> for RunnerState {}

pub struct RunnerState {
    collection_id: Option<String>,
    folder_id: Option<String>,
    target_name: String,
    stop_on_error: bool,
    is_running: bool,
    cancelled: bool,
    results: Vec<RunnerItemResult>,
    selected_index: Option<usize>,
    total_duration_ms: u64,
    active_task: Option<Task<()>>,
    run_seq: u64,
}

impl Default for RunnerState {
    fn default() -> Self {
        Self::new()
    }
}

impl RunnerState {
    pub fn new() -> Self {
        Self {
            collection_id: None,
            folder_id: None,
            target_name: String::new(),
            stop_on_error: false,
            is_running: false,
            cancelled: false,
            results: Vec::new(),
            selected_index: None,
            total_duration_ms: 0,
            active_task: None,
            run_seq: 0,
        }
    }

    pub fn collection_id(&self) -> Option<&str> {
        self.collection_id.as_deref()
    }

    pub fn folder_id(&self) -> Option<&str> {
        self.folder_id.as_deref()
    }

    pub fn target_name(&self) -> &str {
        &self.target_name
    }

    pub fn stop_on_error(&self) -> bool {
        self.stop_on_error
    }

    pub fn is_running(&self) -> bool {
        self.is_running
    }

    #[cfg(test)]
    pub fn cancelled(&self) -> bool {
        self.cancelled
    }

    pub fn results(&self) -> &[RunnerItemResult] {
        &self.results
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected_index
    }

    pub fn total_duration_ms(&self) -> u64 {
        self.total_duration_ms
    }

    pub fn passed_count(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.status == RunnerItemStatus::Passed)
            .count()
    }

    pub fn failed_count(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.status == RunnerItemStatus::Failed)
            .count()
    }

    pub fn skipped_count(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.status == RunnerItemStatus::Skipped)
            .count()
    }

    pub fn prepare(
        &mut self,
        collection: &Collection,
        folder_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.run_seq += 1;
        self.active_task = None;
        self.is_running = false;
        self.cancelled = false;
        self.collection_id = Some(collection.id.clone());
        self.folder_id = folder_id.map(ToOwned::to_owned);
        self.target_name = folder_id
            .and_then(|fid| collection.find_folder(fid))
            .map(|f| f.name.clone())
            .unwrap_or_else(|| collection.name.clone());
        let runnable = collection.collect_runnable_requests(folder_id);
        self.results = runnable
            .into_iter()
            .map(|item| RunnerItemResult {
                request_id: item.request.id,
                request_name: item.request.name,
                folder_path: item.folder_path,
                method: item.request.request.method,
                url: item.request.request.url,
                status: RunnerItemStatus::Pending,
                http_status: None,
                status_text: None,
                duration_ms: None,
                size_bytes: None,
                error: None,
                response: None,
                script_report: ScriptRunReport::default(),
            })
            .collect();
        self.selected_index = None;
        self.total_duration_ms = 0;
        cx.notify();
    }

    pub fn set_stop_on_error(&mut self, stop: bool, cx: &mut Context<Self>) {
        if self.stop_on_error != stop {
            self.stop_on_error = stop;
            cx.notify();
        }
    }

    pub fn select_result(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.results.len() && self.selected_index != Some(index) {
            self.selected_index = Some(index);
            cx.notify();
        }
    }

    pub fn start_run(
        &mut self,
        collection: Collection,
        folder_id: Option<String>,
        globals: Vec<Variable>,
        cx: &mut Context<Self>,
    ) {
        self.prepare(&collection, folder_id.as_deref(), cx);
        let runnable = collection.collect_runnable_requests(folder_id.as_deref());
        if runnable.is_empty() {
            return;
        }
        self.is_running = true;
        self.cancelled = false;
        self.total_duration_ms = 0;
        self.run_seq += 1;
        let seq = self.run_seq;
        let stop_on_error = self.stop_on_error;
        let service = cx.global::<HttpService>().clone();
        let col_id = collection.id.clone();
        let mut current_globals = globals;
        let mut current_col_vars = collection.variables.clone();
        cx.notify();

        let task = cx.spawn(async move |this, cx| {
            for (idx, item) in runnable.into_iter().enumerate() {
                let mut active = true;
                this.update(cx, |state, cx| {
                    if state.run_seq != seq {
                        active = false;
                        return;
                    }
                    if let Some(row) = state.results.get_mut(idx) {
                        row.status = RunnerItemStatus::Running;
                    }
                    cx.notify();
                })
                .ok();
                if !active {
                    return;
                }

                let definition = item.request.request.clone();
                let request_name = item.request.name.clone();
                let mut pre_scripts: Vec<String> = item
                    .ancestor_scripts
                    .iter()
                    .map(|s| s.pre_request.clone())
                    .collect();
                pre_scripts.push(definition.scripts.pre_request.clone());
                let mut post_scripts: Vec<String> = item
                    .ancestor_scripts
                    .iter()
                    .map(|s| s.post_response.clone())
                    .collect();
                post_scripts.push(definition.scripts.post_response.clone());
                let def_for_bg = definition.clone();
                let auths_for_bg = item.ancestor_auths.clone();
                let globals_in = current_globals.clone();
                let col_vars_in = current_col_vars.clone();
                let svc = service.clone();

                let outcome = cx
                    .background_executor()
                    .spawn(async move {
                        let raw = variables::build_raw_request(&def_for_bg);
                        let pre = scripting::run_pre_request_scripts(
                            &pre_scripts,
                            raw,
                            globals_in,
                            col_vars_in,
                        );
                        let mut report = pre.report;
                        let mut mutations = pre.mutations;
                        let resolved = variables::finalize_request_for_send(
                            &pre.request,
                            &def_for_bg.auth,
                            &pre.globals,
                            &pre.collection_vars,
                            &auths_for_bg,
                        );
                        let resolved_snapshot = resolved.clone();
                        let result = svc.send(resolved);
                        let (next_globals, next_col_vars) = if let Ok(ref resp) = result {
                            let post = scripting::run_post_response_scripts(
                                &post_scripts,
                                &resolved_snapshot,
                                resp,
                                pre.globals,
                                pre.collection_vars,
                            );
                            report.merge(post.report);
                            mutations.merge(post.mutations);
                            (post.globals, post.collection_vars)
                        } else {
                            (pre.globals, pre.collection_vars)
                        };
                        (
                            resolved_snapshot,
                            result,
                            report,
                            mutations,
                            next_globals,
                            next_col_vars,
                        )
                    })
                    .await;

                let (resolved_snapshot, result, script_report, mutations, next_g, next_c) = outcome;
                current_globals = next_g;
                current_col_vars = next_c;

                let mut should_stop = false;
                let mut still_current = true;
                this.update(cx, |state, cx| {
                    if state.run_seq != seq {
                        still_current = false;
                        return;
                    }
                    if !mutations.is_empty() {
                        cx.emit(RunnerEvent::VariablesMutated {
                            collection_id: col_id.clone(),
                            mutations,
                        });
                    }
                    let scripts_failed =
                        script_report.failed_tests() > 0 || !script_report.errors.is_empty();
                    let failed = match result {
                        Ok(resp) => {
                            let is_ok = resp.status < 400 && !scripts_failed;
                            state.total_duration_ms += resp.duration_ms;
                            if let Some(row) = state.results.get_mut(idx) {
                                row.url = resolved_snapshot.url.clone();
                                row.status = if is_ok {
                                    RunnerItemStatus::Passed
                                } else {
                                    RunnerItemStatus::Failed
                                };
                                row.http_status = Some(resp.status);
                                row.status_text = Some(resp.status_text.clone());
                                row.duration_ms = Some(resp.duration_ms);
                                row.size_bytes = Some(resp.size_bytes);
                                row.response = Some(resp.clone());
                                row.script_report = script_report;
                            }
                            cx.emit(RunnerEvent::StepCompleted {
                                request_name,
                                definition,
                                resolved_request: resolved_snapshot,
                                response: Some(resp),
                                error: None,
                            });
                            !is_ok
                        }
                        Err(err) => {
                            let msg = err.to_string();
                            if let Some(row) = state.results.get_mut(idx) {
                                row.url = resolved_snapshot.url.clone();
                                row.status = RunnerItemStatus::Failed;
                                row.error = Some(msg.clone());
                                row.script_report = script_report;
                            }
                            cx.emit(RunnerEvent::StepCompleted {
                                request_name,
                                definition,
                                resolved_request: resolved_snapshot,
                                response: None,
                                error: Some(msg),
                            });
                            true
                        }
                    };
                    if stop_on_error && failed {
                        should_stop = true;
                        for rest in state.results.iter_mut().skip(idx + 1) {
                            rest.status = RunnerItemStatus::Skipped;
                        }
                    }
                    cx.notify();
                })
                .ok();

                if !still_current || should_stop {
                    break;
                }
            }

            this.update(cx, |state, cx| {
                if state.run_seq != seq {
                    return;
                }
                state.is_running = false;
                state.active_task = None;
                cx.notify();
            })
            .ok();
        });

        self.active_task = Some(task);
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.is_running {
            return;
        }
        self.run_seq += 1;
        self.active_task = None;
        self.is_running = false;
        self.cancelled = true;
        for row in &mut self.results {
            if matches!(row.status, RunnerItemStatus::Pending | RunnerItemStatus::Running) {
                row.status = RunnerItemStatus::Skipped;
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::models::collection::{CollectionNode, FolderItem, SavedRequest};
    use crate::models::http::RequestError;
    use crate::services::http::HttpTransport;

    struct ScriptedTransport {
        urls: Arc<Mutex<Vec<String>>>,
        fail_on: Option<String>,
    }

    impl HttpTransport for ScriptedTransport {
        fn send(&self, request: HttpRequestData) -> Result<HttpResponseData, RequestError> {
            self.urls.lock().unwrap().push(request.url.clone());
            if self
                .fail_on
                .as_deref()
                .is_some_and(|needle| request.url.contains(needle))
            {
                return Ok(HttpResponseData {
                    status: 500,
                    status_text: "Internal Server Error".to_string(),
                    headers: Vec::new(),
                    body_bytes: Vec::new(),
                    body_text: "boom".to_string(),
                    duration_ms: 10,
                    size_bytes: 4,
                });
            }
            Ok(HttpResponseData {
                status: 200,
                status_text: "OK".to_string(),
                headers: Vec::new(),
                body_bytes: b"ok".to_vec(),
                body_text: "ok".to_string(),
                duration_ms: 5,
                size_bytes: 2,
            })
        }
    }

    fn make_collection() -> (Collection, String) {
        let mut col = Collection::new("Suite");
        let mut folder = FolderItem::new("Flow");
        let fid = folder.id.clone();
        for name in ["step1", "step2", "step3"] {
            let mut req = SavedRequest::new(name);
            req.request.url = format!("https://example.com/{name}");
            folder.items.push(CollectionNode::Request(req));
        }
        col.items.push(CollectionNode::Folder(folder));
        (col, fid)
    }

    #[gpui::test]
    async fn runs_folder_requests_sequentially_in_order(cx: &mut TestAppContext) {
        let urls = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(HttpService::new(Arc::new(ScriptedTransport {
            urls: urls.clone(),
            fail_on: None,
        })));

        let runner = cx.new(|_| RunnerState::new());
        let events = Arc::new(Mutex::new(Vec::new()));
        let events_ref = events.clone();
        let _sub = cx.update(|cx| {
            cx.subscribe(&runner, move |_, event, _| {
                if let RunnerEvent::StepCompleted { request_name, .. } = event {
                    events_ref.lock().unwrap().push(request_name.clone());
                }
            })
        });

        let (col, fid) = make_collection();
        runner.update(cx, |r, cx| {
            r.start_run(col, Some(fid), Vec::new(), cx);
        });
        cx.run_until_parked();

        assert_eq!(
            *urls.lock().unwrap(),
            vec![
                "https://example.com/step1",
                "https://example.com/step2",
                "https://example.com/step3"
            ]
        );
        assert_eq!(*events.lock().unwrap(), vec!["step1", "step2", "step3"]);
        runner.read_with(cx, |r, _| {
            assert!(!r.is_running());
            assert!(!r.cancelled());
            assert_eq!(r.passed_count(), 3);
            assert_eq!(r.failed_count(), 0);
            assert_eq!(r.total_duration_ms(), 15);
        });
    }

    #[gpui::test]
    async fn stop_on_error_skips_remaining_requests(cx: &mut TestAppContext) {
        let urls = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(HttpService::new(Arc::new(ScriptedTransport {
            urls: urls.clone(),
            fail_on: Some("step2".to_string()),
        })));

        let runner = cx.new(|_| RunnerState::new());
        let (col, fid) = make_collection();
        runner.update(cx, |r, cx| {
            r.set_stop_on_error(true, cx);
            r.start_run(col, Some(fid), Vec::new(), cx);
        });
        cx.run_until_parked();

        assert_eq!(
            *urls.lock().unwrap(),
            vec!["https://example.com/step1", "https://example.com/step2"]
        );
        runner.read_with(cx, |r, _| {
            assert_eq!(r.passed_count(), 1);
            assert_eq!(r.failed_count(), 1);
            assert_eq!(r.skipped_count(), 1);
            assert_eq!(r.results()[2].status, RunnerItemStatus::Skipped);
        });
    }
}
