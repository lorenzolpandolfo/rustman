use std::path::{Path, PathBuf};

use gpui::{Context, EventEmitter, Task};

use crate::models::auth::AuthConfig;
use crate::models::collection::{RequestDefinition, SavedRequest};
use crate::models::history::HistoryEntry;
use crate::models::http::{
    FormDataField, FormDataFieldType, HttpMethod, HttpRequestData, HttpResponseData, KeyValueItem,
    RawContentType, RequestBody, RequestBodyKind, RequestError,
};
use crate::models::script::{ScriptConfig, ScriptRunReport, VariableMutations};
use crate::models::variable::Variable;
use crate::services::http::HttpService;
use crate::services::{scripting, url_params, variables};
use crate::state::tabs::OpenTab;

#[derive(Debug, Clone)]
pub enum RequestStateEvent {
    Executed {
        request_name: String,
        definition: RequestDefinition,
        resolved_request: HttpRequestData,
        response: Option<HttpResponseData>,
        error: Option<String>,
    },
    VariablesMutated {
        collection_id: Option<String>,
        mutations: VariableMutations,
    },
}

impl EventEmitter<RequestStateEvent> for RequestState {}

pub struct RequestState {
    active_collection_id: Option<String>,
    active_request_id: Option<String>,
    request_name: String,
    is_dirty: bool,
    method: HttpMethod,
    url: String,
    query_params: Vec<KeyValueItem>,
    headers: Vec<KeyValueItem>,
    auth: AuthConfig,
    scripts: ScriptConfig,
    body_kind: RequestBodyKind,
    raw_content: String,
    raw_content_type: RawContentType,
    url_encoded_items: Vec<KeyValueItem>,
    form_data_fields: Vec<FormDataField>,
    binary_file_path: Option<PathBuf>,
    graphql_query: String,
    graphql_variables: String,
    next_kv_id: u64,
    is_loading: bool,
    response: Option<HttpResponseData>,
    script_report: ScriptRunReport,
    error: Option<String>,
    active_task: Option<Task<()>>,
    request_seq: u64,
    load_generation: u64,
}

impl Default for RequestState {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestState {
    pub fn new() -> Self {
        Self {
            active_collection_id: None,
            active_request_id: None,
            request_name: "Untitled Request".to_string(),
            is_dirty: false,
            method: HttpMethod::Get,
            url: String::new(),
            query_params: Vec::new(),
            headers: Vec::new(),
            auth: AuthConfig::Inherit,
            scripts: ScriptConfig::default(),
            body_kind: RequestBodyKind::None,
            raw_content: String::new(),
            raw_content_type: RawContentType::Json,
            url_encoded_items: Vec::new(),
            form_data_fields: Vec::new(),
            binary_file_path: None,
            graphql_query: String::new(),
            graphql_variables: String::new(),
            next_kv_id: 0,
            is_loading: false,
            response: None,
            script_report: ScriptRunReport::default(),
            error: None,
            active_task: None,
            request_seq: 0,
            load_generation: 0,
        }
    }

    pub fn load_generation(&self) -> u64 {
        self.load_generation
    }

    pub fn active_collection_id(&self) -> Option<&str> {
        self.active_collection_id.as_deref()
    }

    pub fn active_request_id(&self) -> Option<&str> {
        self.active_request_id.as_deref()
    }

    pub fn request_name(&self) -> &str {
        &self.request_name
    }

    pub fn is_dirty(&self) -> bool {
        self.is_dirty
    }

    #[cfg(test)]
    pub fn set_request_name(&mut self, name: String, cx: &mut Context<Self>) {
        if self.request_name != name {
            self.request_name = name;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn sync_active_request_name(&mut self, name: String, cx: &mut Context<Self>) {
        if self.request_name != name {
            self.request_name = name;
            cx.notify();
        }
    }

    pub fn sync_moved_collection(
        &mut self,
        request_ids: &[String],
        new_collection_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self
            .active_request_id
            .as_deref()
            .is_some_and(|rid| request_ids.iter().any(|id| id == rid))
        {
            self.active_collection_id = new_collection_id.map(ToOwned::to_owned);
            cx.notify();
        }
    }

    pub fn to_definition(&self) -> RequestDefinition {
        RequestDefinition {
            method: self.method,
            url: self.url.clone(),
            query_params: self.query_params.clone(),
            headers: self.headers.clone(),
            body: self.current_body(),
            auth: self.auth.clone(),
            scripts: self.scripts.clone(),
        }
    }

    fn apply_definition(&mut self, def: &RequestDefinition) {
        self.method = def.method;
        self.url = def.url.clone();
        self.query_params = def.query_params.clone();
        self.headers = def.headers.clone();
        self.auth = def.auth.clone();
        self.scripts = def.scripts.clone();

        self.raw_content.clear();
        self.raw_content_type = RawContentType::Json;
        self.url_encoded_items.clear();
        self.form_data_fields.clear();
        self.binary_file_path = None;
        self.graphql_query.clear();
        self.graphql_variables.clear();

        self.body_kind = def.body.kind();
        match &def.body {
            RequestBody::None => {}
            RequestBody::Raw {
                content,
                content_type,
            } => {
                self.raw_content = content.clone();
                self.raw_content_type = *content_type;
            }
            RequestBody::FormUrlEncoded(items) => {
                self.url_encoded_items = items.clone();
            }
            RequestBody::FormData(fields) => {
                self.form_data_fields = fields.clone();
            }
            RequestBody::Binary { file_path } => {
                self.binary_file_path = file_path.clone();
            }
            RequestBody::GraphQL { query, variables } => {
                self.graphql_query = query.clone();
                self.graphql_variables = variables.clone();
            }
        }
    }

    pub fn load_saved_request(
        &mut self,
        collection_id: Option<String>,
        saved: &SavedRequest,
        cx: &mut Context<Self>,
    ) {
        self.load_generation = self.load_generation.wrapping_add(1);
        self.request_seq += 1;
        self.active_task = None;
        self.is_loading = false;
        self.active_collection_id = collection_id;
        self.active_request_id = Some(saved.id.clone());
        self.request_name = saved.name.clone();
        self.is_dirty = false;
        self.apply_definition(&saved.request);
        self.response = None;
        self.script_report = ScriptRunReport::default();
        self.error = None;
        cx.notify();
    }

    pub fn load_tab_state(&mut self, tab: &OpenTab, cx: &mut Context<Self>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        self.request_seq += 1;
        self.active_task = None;
        self.is_loading = false;
        self.active_collection_id = tab.collection_id.clone();
        self.active_request_id = tab.request_id.clone();
        self.request_name = tab.name.clone();
        self.is_dirty = tab.is_dirty;
        self.apply_definition(&tab.definition);
        self.response = None;
        self.script_report = ScriptRunReport::default();
        self.error = None;
        cx.notify();
    }

    pub fn reset_blank_in_collection(
        &mut self,
        collection_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.load_generation = self.load_generation.wrapping_add(1);
        self.request_seq += 1;
        self.active_task = None;
        self.is_loading = false;
        self.active_collection_id = collection_id;
        self.active_request_id = None;
        self.request_name = "Untitled Request".to_string();
        self.is_dirty = false;
        self.apply_definition(&RequestDefinition::default());
        self.response = None;
        self.script_report = ScriptRunReport::default();
        self.error = None;
        cx.notify();
    }

    pub fn reset_blank(&mut self, cx: &mut Context<Self>) {
        self.reset_blank_in_collection(None, cx);
    }

    pub fn load_history_entry(&mut self, entry: &HistoryEntry, cx: &mut Context<Self>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        self.request_seq += 1;
        self.active_task = None;
        self.is_loading = false;
        self.active_collection_id = None;
        self.active_request_id = None;
        self.request_name = entry.summary.request_name.clone();
        self.is_dirty = true;
        self.apply_definition(&entry.request_definition);
        self.response = entry.response.clone();
        self.script_report = ScriptRunReport::default();
        self.error = entry.summary.error.clone();
        cx.notify();
    }

    pub fn mark_saved(
        &mut self,
        collection_id: Option<String>,
        request_id: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.active_collection_id = collection_id;
        self.active_request_id = Some(request_id);
        self.request_name = name;
        self.is_dirty = false;
        cx.notify();
    }

    pub fn clear_active_binding(&mut self, cx: &mut Context<Self>) {
        self.active_collection_id = None;
        self.active_request_id = None;
        self.is_dirty = true;
        cx.notify();
    }

    pub fn method(&self) -> HttpMethod {
        self.method
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn query_params(&self) -> &[KeyValueItem] {
        &self.query_params
    }

    pub fn headers(&self) -> &[KeyValueItem] {
        &self.headers
    }

    pub fn auth(&self) -> &AuthConfig {
        &self.auth
    }

    pub fn set_auth(&mut self, auth: AuthConfig, cx: &mut Context<Self>) {
        if self.auth != auth {
            self.auth = auth;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn scripts(&self) -> &ScriptConfig {
        &self.scripts
    }

    pub fn set_pre_request_script(&mut self, script: String, cx: &mut Context<Self>) {
        if self.scripts.pre_request != script {
            self.scripts.pre_request = script;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn set_post_response_script(&mut self, script: String, cx: &mut Context<Self>) {
        if self.scripts.post_response != script {
            self.scripts.post_response = script;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn script_report(&self) -> &ScriptRunReport {
        &self.script_report
    }

    pub fn body_kind(&self) -> RequestBodyKind {
        self.body_kind
    }

    pub fn raw_content(&self) -> &str {
        &self.raw_content
    }

    pub fn raw_content_type(&self) -> RawContentType {
        self.raw_content_type
    }

    pub fn url_encoded_items(&self) -> &[KeyValueItem] {
        &self.url_encoded_items
    }

    pub fn form_data_fields(&self) -> &[FormDataField] {
        &self.form_data_fields
    }

    pub fn binary_file_path(&self) -> Option<&Path> {
        self.binary_file_path.as_deref()
    }

    pub fn graphql_query(&self) -> &str {
        &self.graphql_query
    }

    pub fn graphql_variables(&self) -> &str {
        &self.graphql_variables
    }

    pub fn current_body(&self) -> RequestBody {
        match self.body_kind {
            RequestBodyKind::None => RequestBody::None,
            RequestBodyKind::FormData => RequestBody::FormData(self.form_data_fields.clone()),
            RequestBodyKind::FormUrlEncoded => {
                RequestBody::FormUrlEncoded(self.url_encoded_items.clone())
            }
            RequestBodyKind::Raw => RequestBody::Raw {
                content: self.raw_content.clone(),
                content_type: self.raw_content_type,
            },
            RequestBodyKind::Binary => RequestBody::Binary {
                file_path: self.binary_file_path.clone(),
            },
            RequestBodyKind::GraphQL => RequestBody::GraphQL {
                query: self.graphql_query.clone(),
                variables: self.graphql_variables.clone(),
            },
        }
    }

    pub fn active_query_param_count(&self) -> usize {
        self.query_params.iter().filter(|item| item.is_active()).count()
    }

    pub fn active_header_count(&self) -> usize {
        self.headers.iter().filter(|item| item.is_active()).count()
    }

    pub fn is_loading(&self) -> bool {
        self.is_loading
    }

    pub fn response(&self) -> Option<&HttpResponseData> {
        self.response.as_ref()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn alloc_kv_id(&mut self) -> String {
        self.next_kv_id += 1;
        format!("kv-{}", self.next_kv_id)
    }

    fn sync_url_from_query_params(&mut self) {
        self.url = url_params::apply_query_params(&self.url, &self.query_params);
    }

    pub fn set_method(&mut self, method: HttpMethod, cx: &mut Context<Self>) {
        if self.method != method {
            self.method = method;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn set_url(&mut self, url: String, cx: &mut Context<Self>) {
        if self.url == url {
            return;
        }
        self.url = url;
        self.is_dirty = true;
        let mut next_id = self.next_kv_id;
        let mut alloc = || {
            next_id += 1;
            format!("kv-{next_id}")
        };
        self.query_params = url_params::parse_query_params(&self.url, &self.query_params, &mut alloc);
        self.next_kv_id = next_id;
        cx.notify();
    }

    pub fn add_query_param(&mut self, cx: &mut Context<Self>) -> String {
        let id = self.alloc_kv_id();
        self.query_params.push(KeyValueItem::new(id.clone(), "", ""));
        self.is_dirty = true;
        cx.notify();
        id
    }

    pub fn update_query_param_key(&mut self, id: &str, key: String, cx: &mut Context<Self>) {
        if let Some(item) = self.query_params.iter_mut().find(|item| item.id == id)
            && item.key != key
        {
            item.key = key;
            self.sync_url_from_query_params();
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn update_query_param_value(&mut self, id: &str, value: String, cx: &mut Context<Self>) {
        if let Some(item) = self.query_params.iter_mut().find(|item| item.id == id)
            && item.value != value
        {
            item.value = value;
            self.sync_url_from_query_params();
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn toggle_query_param(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(item) = self.query_params.iter_mut().find(|item| item.id == id) {
            item.enabled = !item.enabled;
            self.sync_url_from_query_params();
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn remove_query_param(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = self.query_params.len();
        self.query_params.retain(|item| item.id != id);
        if self.query_params.len() != before {
            self.sync_url_from_query_params();
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn add_header(&mut self, cx: &mut Context<Self>) -> String {
        let id = self.alloc_kv_id();
        self.headers.push(KeyValueItem::new(id.clone(), "", ""));
        self.is_dirty = true;
        cx.notify();
        id
    }

    pub fn update_header_key(&mut self, id: &str, key: String, cx: &mut Context<Self>) {
        if let Some(item) = self.headers.iter_mut().find(|item| item.id == id)
            && item.key != key
        {
            item.key = key;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn update_header_value(&mut self, id: &str, value: String, cx: &mut Context<Self>) {
        if let Some(item) = self.headers.iter_mut().find(|item| item.id == id)
            && item.value != value
        {
            item.value = value;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn toggle_header(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(item) = self.headers.iter_mut().find(|item| item.id == id) {
            item.enabled = !item.enabled;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn remove_header(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = self.headers.len();
        self.headers.retain(|item| item.id != id);
        if self.headers.len() != before {
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn set_body_kind(&mut self, kind: RequestBodyKind, cx: &mut Context<Self>) {
        if self.body_kind != kind {
            self.body_kind = kind;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn set_raw_content(&mut self, content: String, cx: &mut Context<Self>) {
        if self.raw_content != content {
            self.raw_content = content;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn set_raw_content_type(&mut self, content_type: RawContentType, cx: &mut Context<Self>) {
        if self.raw_content_type != content_type {
            self.raw_content_type = content_type;
            self.is_dirty = true;
            cx.notify();
        }
    }

    pub fn beautify_raw_json(&mut self, cx: &mut Context<Self>) -> bool {
        match crate::services::code_editor::repair_and_beautify_json(&self.raw_content) {
            Ok(pretty) => {
                self.raw_content = pretty;
                self.error = None;
                cx.notify();
                true
            }
            Err(err) => {
                self.error = Some(err);
                cx.notify();
                false
            }
        }
    }

    pub fn add_url_encoded_item(&mut self, cx: &mut Context<Self>) -> String {
        let id = self.alloc_kv_id();
        self.url_encoded_items
            .push(KeyValueItem::new(id.clone(), "", ""));
        cx.notify();
        id
    }

    pub fn update_url_encoded_key(&mut self, id: &str, key: String, cx: &mut Context<Self>) {
        if let Some(item) = self.url_encoded_items.iter_mut().find(|item| item.id == id)
            && item.key != key
        {
            item.key = key;
            cx.notify();
        }
    }

    pub fn update_url_encoded_value(&mut self, id: &str, value: String, cx: &mut Context<Self>) {
        if let Some(item) = self.url_encoded_items.iter_mut().find(|item| item.id == id)
            && item.value != value
        {
            item.value = value;
            cx.notify();
        }
    }

    pub fn toggle_url_encoded_item(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(item) = self.url_encoded_items.iter_mut().find(|item| item.id == id) {
            item.enabled = !item.enabled;
            cx.notify();
        }
    }

    pub fn remove_url_encoded_item(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = self.url_encoded_items.len();
        self.url_encoded_items.retain(|item| item.id != id);
        if self.url_encoded_items.len() != before {
            cx.notify();
        }
    }

    pub fn add_form_data_field(&mut self, cx: &mut Context<Self>) -> String {
        let id = self.alloc_kv_id();
        self.form_data_fields
            .push(FormDataField::new_text(id.clone(), "", ""));
        cx.notify();
        id
    }

    pub fn update_form_data_key(&mut self, id: &str, key: String, cx: &mut Context<Self>) {
        if let Some(field) = self.form_data_fields.iter_mut().find(|f| f.id == id)
            && field.key != key
        {
            field.key = key;
            cx.notify();
        }
    }

    pub fn update_form_data_value(&mut self, id: &str, value: String, cx: &mut Context<Self>) {
        if let Some(field) = self.form_data_fields.iter_mut().find(|f| f.id == id)
            && field.value != value
        {
            field.value = value;
            cx.notify();
        }
    }

    pub fn set_form_data_field_type(
        &mut self,
        id: &str,
        field_type: FormDataFieldType,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = self.form_data_fields.iter_mut().find(|f| f.id == id)
            && field.field_type != field_type
        {
            field.field_type = field_type;
            field.value.clear();
            cx.notify();
        }
    }

    pub fn toggle_form_data_field(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(field) = self.form_data_fields.iter_mut().find(|f| f.id == id) {
            field.enabled = !field.enabled;
            cx.notify();
        }
    }

    pub fn remove_form_data_field(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = self.form_data_fields.len();
        self.form_data_fields.retain(|f| f.id != id);
        if self.form_data_fields.len() != before {
            cx.notify();
        }
    }

    pub fn set_binary_file_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.binary_file_path != path {
            self.binary_file_path = path;
            cx.notify();
        }
    }

    pub fn set_graphql_query(&mut self, query: String, cx: &mut Context<Self>) {
        if self.graphql_query != query {
            self.graphql_query = query;
            cx.notify();
        }
    }

    pub fn set_graphql_variables(&mut self, variables: String, cx: &mut Context<Self>) {
        if self.graphql_variables != variables {
            self.graphql_variables = variables;
            cx.notify();
        }
    }

    pub fn beautify_graphql_variables_json(&mut self, cx: &mut Context<Self>) -> bool {
        if self.graphql_variables.trim().is_empty() {
            return false;
        }
        match crate::services::code_editor::repair_and_beautify_json(&self.graphql_variables) {
            Ok(pretty) => {
                self.graphql_variables = pretty;
                self.error = None;
                cx.notify();
                true
            }
            Err(err) => {
                self.error = Some(err);
                cx.notify();
                false
            }
        }
    }

    #[cfg(test)]
    pub fn set_response_for_test(
        &mut self,
        response: HttpResponseData,
        cx: &mut Context<Self>,
    ) {
        self.response = Some(response);
        self.error = None;
        self.is_loading = false;
        cx.notify();
    }

    pub fn load_parsed_curl(&mut self, raw_curl: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let parsed = crate::services::curl::parse_curl(raw_curl).map_err(|err| err.to_string())?;
        self.method = parsed.method;
        self.url = parsed.url;
        let mut next_id = self.next_kv_id;
        let mut alloc = || {
            next_id += 1;
            format!("kv-{next_id}")
        };
        self.query_params = url_params::parse_query_params(&self.url, &[], &mut alloc);
        self.headers = parsed
            .headers
            .into_iter()
            .map(|h| KeyValueItem::new(alloc(), h.key, h.value))
            .collect();
        self.next_kv_id = next_id;

        match parsed.body {
            RequestBody::None => {
                self.body_kind = RequestBodyKind::None;
            }
            RequestBody::Raw {
                content,
                content_type,
            } => {
                self.body_kind = RequestBodyKind::Raw;
                self.raw_content = content;
                self.raw_content_type = content_type;
            }
            RequestBody::FormUrlEncoded(items) => {
                self.body_kind = RequestBodyKind::FormUrlEncoded;
                self.url_encoded_items = items
                    .into_iter()
                    .map(|item| KeyValueItem::new(self.alloc_kv_id(), item.key, item.value))
                    .collect();
            }
            RequestBody::FormData(fields) => {
                self.body_kind = RequestBodyKind::FormData;
                self.form_data_fields = fields
                    .into_iter()
                    .map(|mut field| {
                        field.id = self.alloc_kv_id();
                        field
                    })
                    .collect();
            }
            RequestBody::Binary { file_path } => {
                self.body_kind = RequestBodyKind::Binary;
                self.binary_file_path = file_path;
            }
            RequestBody::GraphQL { query, variables } => {
                self.body_kind = RequestBodyKind::GraphQL;
                self.graphql_query = query;
                self.graphql_variables = variables;
            }
        }

        self.load_generation = self.load_generation.wrapping_add(1);
        self.error = None;
        self.is_dirty = true;
        cx.notify();
        Ok(())
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if !self.is_loading {
            return;
        }
        self.request_seq += 1;
        self.active_task = None;
        self.is_loading = false;
        self.error = Some(RequestError::Cancelled.to_string());
        cx.notify();
    }

    pub fn send(&mut self, cx: &mut Context<Self>) {
        self.send_with_context(&[], &[], &[], cx);
    }

    pub fn send_with_context(
        &mut self,
        globals: &[Variable],
        collection_vars: &[Variable],
        ancestors: &[(String, AuthConfig)],
        cx: &mut Context<Self>,
    ) {
        self.send_with_scripts(globals, collection_vars, ancestors, &[], cx);
    }

    pub fn send_with_scripts(
        &mut self,
        globals: &[Variable],
        collection_vars: &[Variable],
        ancestors: &[(String, AuthConfig)],
        ancestor_scripts: &[ScriptConfig],
        cx: &mut Context<Self>,
    ) {
        self.request_seq += 1;
        let seq = self.request_seq;
        self.is_loading = true;
        self.error = None;
        self.script_report = ScriptRunReport::default();
        self.active_task = None;

        let collection_id = self.active_collection_id.clone();
        let request_name = self.request_name.clone();
        let definition = self.to_definition();
        let globals_owned = globals.to_vec();
        let col_vars_owned = collection_vars.to_vec();
        let ancestors_owned = ancestors.to_vec();
        let mut pre_scripts: Vec<String> = ancestor_scripts
            .iter()
            .map(|s| s.pre_request.clone())
            .collect();
        pre_scripts.push(definition.scripts.pre_request.clone());
        let mut post_scripts: Vec<String> = ancestor_scripts
            .iter()
            .map(|s| s.post_response.clone())
            .collect();
        post_scripts.push(definition.scripts.post_response.clone());
        let service = cx.global::<HttpService>().clone();
        cx.notify();

        let task = cx.spawn(async move |this, cx| {
            let def_for_bg = definition.clone();
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let raw = variables::build_raw_request(&def_for_bg);
                    let pre = scripting::run_pre_request_scripts(
                        &pre_scripts,
                        raw,
                        globals_owned,
                        col_vars_owned,
                    );
                    let mut report = pre.report;
                    let mut mutations = pre.mutations;
                    let final_request = variables::finalize_request_for_send(
                        &pre.request,
                        &def_for_bg.auth,
                        &pre.globals,
                        &pre.collection_vars,
                        &ancestors_owned,
                    );
                    let resolved_snapshot = final_request.clone();
                    let result = service.send(final_request);
                    if let Ok(ref response) = result {
                        let post = scripting::run_post_response_scripts(
                            &post_scripts,
                            &resolved_snapshot,
                            response,
                            pre.globals,
                            pre.collection_vars,
                        );
                        report.merge(post.report);
                        mutations.merge(post.mutations);
                    }
                    (resolved_snapshot, result, report, mutations)
                })
                .await;

            let (resolved_snapshot, result, report, mutations) = outcome;

            this.update(cx, |state, cx| {
                if state.request_seq != seq {
                    return;
                }
                state.active_task = None;
                state.is_loading = false;
                state.script_report = report;
                if !mutations.is_empty() {
                    cx.emit(RequestStateEvent::VariablesMutated {
                        collection_id,
                        mutations,
                    });
                }
                match result {
                    Ok(response) => {
                        state.response = Some(response.clone());
                        state.error = None;
                        cx.emit(RequestStateEvent::Executed {
                            request_name,
                            definition,
                            resolved_request: resolved_snapshot,
                            response: Some(response),
                            error: None,
                        });
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        state.error = Some(msg.clone());
                        cx.emit(RequestStateEvent::Executed {
                            request_name,
                            definition,
                            resolved_request: resolved_snapshot,
                            response: None,
                            error: Some(msg),
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        });

        self.active_task = Some(task);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::models::http::{HttpHeader, HttpRequestData};
    use crate::services::http::HttpTransport;

    struct FakeTransport {
        result: Result<HttpResponseData, RequestError>,
        captured: Arc<Mutex<Vec<HttpRequestData>>>,
    }

    impl HttpTransport for FakeTransport {
        fn send(&self, request: HttpRequestData) -> Result<HttpResponseData, RequestError> {
            self.captured.lock().unwrap().push(request);
            self.result.clone()
        }
    }

    fn sample_response() -> HttpResponseData {
        HttpResponseData {
            status: 200,
            status_text: "OK".to_string(),
            headers: vec![HttpHeader {
                name: "content-type".to_string(),
                value: "application/json".to_string(),
            }],
            body_bytes: br#"{"ok":true}"#.to_vec(),
            body_text: r#"{"ok":true}"#.to_string(),
            duration_ms: 15,
            size_bytes: 11,
        }
    }

    #[gpui::test]
    async fn send_transitions_loading_to_response(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let fake = FakeTransport {
            result: Ok(sample_response()),
            captured: captured.clone(),
        };
        cx.set_global(HttpService::new(Arc::new(fake)));

        let state = cx.new(|_| RequestState::new());
        state.update(cx, |s, cx| {
            s.set_method(HttpMethod::Post, cx);
            s.set_url("https://api.example.com/test".to_string(), cx);
            s.send(cx);
            assert!(s.is_loading());
            assert!(s.error().is_none());
        });

        cx.run_until_parked();

        state.read_with(cx, |s, _| {
            assert!(!s.is_loading());
            assert!(s.error().is_none());
            assert_eq!(s.response().unwrap().status, 200);
        });

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, HttpMethod::Post);
        assert_eq!(requests[0].url, "https://api.example.com/test");
    }

    #[gpui::test]
    async fn send_transitions_loading_to_error(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let fake = FakeTransport {
            result: Err(RequestError::Network("connection refused".to_string())),
            captured,
        };
        cx.set_global(HttpService::new(Arc::new(fake)));

        let state = cx.new(|_| RequestState::new());
        state.update(cx, |s, cx| {
            s.set_url("http://localhost:9".to_string(), cx);
            s.send(cx);
        });

        cx.run_until_parked();

        state.read_with(cx, |s, _| {
            assert!(!s.is_loading());
            assert!(s.response().is_none());
            assert_eq!(s.error(), Some("Network error: connection refused"));
        });
    }

    #[gpui::test]
    async fn cancel_stops_loading_request(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let fake = FakeTransport {
            result: Ok(sample_response()),
            captured,
        };
        cx.set_global(HttpService::new(Arc::new(fake)));

        let state = cx.new(|_| RequestState::new());
        state.update(cx, |s, cx| {
            s.set_url("https://api.example.com/slow".to_string(), cx);
            s.send(cx);
            assert!(s.is_loading());
            s.cancel(cx);
            assert!(!s.is_loading());
            assert_eq!(s.error(), Some("Request cancelled"));
        });

        cx.run_until_parked();

        state.read_with(cx, |s, _| {
            assert!(!s.is_loading());
            assert!(s.response().is_none());
            assert_eq!(s.error(), Some("Request cancelled"));
        });
    }

    #[gpui::test]
    fn url_and_query_params_sync_bidirectionally(cx: &mut TestAppContext) {
        let state = cx.new(|_| RequestState::new());
        state.update(cx, |s, cx| {
            s.set_url("https://api.example.com/users?page=1&limit=20".to_string(), cx);
            assert_eq!(s.query_params().len(), 2);
            assert_eq!(s.active_query_param_count(), 2);

            let limit_id = s.query_params()[1].id.clone();
            s.update_query_param_value(&limit_id, "50".to_string(), cx);
            assert_eq!(s.url(), "https://api.example.com/users?page=1&limit=50");

            s.toggle_query_param(&limit_id, cx);
            assert_eq!(s.url(), "https://api.example.com/users?page=1");
            assert_eq!(s.active_query_param_count(), 1);

            s.set_url("https://api.example.com/users?page=3".to_string(), cx);
            assert_eq!(s.query_params().len(), 2);
            assert_eq!(s.query_params()[0].value, "3");
            assert!(!s.query_params()[1].enabled);

            let new_id = s.add_query_param(cx);
            s.update_query_param_key(&new_id, "sort".to_string(), cx);
            s.update_query_param_value(&new_id, "asc".to_string(), cx);
            assert_eq!(s.url(), "https://api.example.com/users?page=3&sort=asc");

            let page_id = s.query_params()[0].id.clone();
            s.remove_query_param(&page_id, cx);
            assert_eq!(s.url(), "https://api.example.com/users?sort=asc");
        });
    }

    #[gpui::test]
    async fn send_includes_only_active_headers(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let fake = FakeTransport {
            result: Ok(sample_response()),
            captured: captured.clone(),
        };
        cx.set_global(HttpService::new(Arc::new(fake)));

        let state = cx.new(|_| RequestState::new());
        state.update(cx, |s, cx| {
            s.set_url("https://api.example.com/data".to_string(), cx);
            let h1 = s.add_header(cx);
            s.update_header_key(&h1, " X-Token ".to_string(), cx);
            s.update_header_value(&h1, "abc".to_string(), cx);

            let h2 = s.add_header(cx);
            s.update_header_key(&h2, "X-Disabled".to_string(), cx);
            s.update_header_value(&h2, "nope".to_string(), cx);
            s.toggle_header(&h2, cx);

            let h3 = s.add_header(cx);
            s.update_header_key(&h3, "   ".to_string(), cx);
            s.update_header_value(&h3, "empty".to_string(), cx);

            assert_eq!(s.active_header_count(), 1);
            s.send(cx);
        });

        cx.run_until_parked();

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].headers,
            vec![HttpHeader {
                name: "X-Token".to_string(),
                value: "abc".to_string(),
            }]
        );
    }

    #[gpui::test]
    fn switching_body_kind_preserves_drafts_and_beautifies_json(cx: &mut TestAppContext) {
        let state = cx.new(|_| RequestState::new());
        state.update(cx, |s, cx| {
            s.set_body_kind(RequestBodyKind::Raw, cx);
            s.set_raw_content(r#"{"a":1 "b":2"#.to_string(), cx);
            s.beautify_raw_json(cx);
            assert_eq!(s.raw_content(), "{\n  \"a\": 1,\n  \"b\": 2\n}");
            assert!(s.error().is_none());

            s.set_body_kind(RequestBodyKind::GraphQL, cx);
            s.set_graphql_query("{ viewer { id } }".to_string(), cx);
            s.set_graphql_variables(r#"{ id: 1, }"#.to_string(), cx);
            s.beautify_graphql_variables_json(cx);
            assert_eq!(s.graphql_variables(), "{\n  \"id\": 1\n}");
            assert!(s.error().is_none());

            s.set_body_kind(RequestBodyKind::Raw, cx);
            assert_eq!(
                s.current_body(),
                RequestBody::Raw {
                    content: "{\n  \"a\": 1,\n  \"b\": 2\n}".to_string(),
                    content_type: RawContentType::Json,
                }
            );
        });
    }

    #[gpui::test]
    async fn send_forwards_active_body_variant(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let fake = FakeTransport {
            result: Ok(sample_response()),
            captured: captured.clone(),
        };
        cx.set_global(HttpService::new(Arc::new(fake)));

        let state = cx.new(|_| RequestState::new());
        state.update(cx, |s, cx| {
            s.set_method(HttpMethod::Post, cx);
            s.set_url("https://api.example.com/graphql".to_string(), cx);
            s.set_body_kind(RequestBodyKind::GraphQL, cx);
            s.set_graphql_query("{ ping }".to_string(), cx);
            s.set_graphql_variables(r#"{"x":true}"#.to_string(), cx);
            s.send(cx);
        });

        cx.run_until_parked();

        state.update(cx, |s, cx| {
            s.set_body_kind(RequestBodyKind::FormUrlEncoded, cx);
            let id = s.add_url_encoded_item(cx);
            s.update_url_encoded_key(&id, "k".to_string(), cx);
            s.update_url_encoded_value(&id, "v".to_string(), cx);
            s.send(cx);
        });

        cx.run_until_parked();

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests[0].body,
            RequestBody::GraphQL {
                query: "{ ping }".to_string(),
                variables: r#"{"x":true}"#.to_string(),
            }
        );
        assert!(matches!(requests[1].body, RequestBody::FormUrlEncoded(_)));
    }

    #[gpui::test]
    fn load_parsed_curl_populates_request_and_keeps_state_on_error(cx: &mut TestAppContext) {
        let state = cx.new(|_| RequestState::new());
        state.update(cx, |s, cx| {
            let cmd = r#"curl -X PATCH "https://api.example.com/items?dry=true" -H "Authorization: Bearer tok" --data-raw '{"title":"hi"}'"#;
            assert!(s.load_parsed_curl(cmd, cx).is_ok());
            assert_eq!(s.method(), HttpMethod::Patch);
            assert_eq!(s.url(), "https://api.example.com/items?dry=true");
            assert_eq!(s.query_params().len(), 1);
            assert_eq!(s.headers().len(), 1);
            assert_eq!(s.headers()[0].key, "Authorization");
            assert_eq!(s.body_kind(), RequestBodyKind::Raw);
            assert_eq!(s.raw_content_type(), RawContentType::Json);
            assert_eq!(s.raw_content(), "{\n  \"title\": \"hi\"\n}");

            assert!(s.load_parsed_curl("curl -X GET", cx).is_err());
            assert_eq!(s.method(), HttpMethod::Patch);
        });
    }

    #[gpui::test]
    fn load_saved_request_resets_dirty_and_round_trips_definition(cx: &mut TestAppContext) {
        let state = cx.new(|_| RequestState::new());
        let mut saved = SavedRequest::new("Get Profile");
        saved.request.method = HttpMethod::Put;
        saved.request.url = "https://api.example.com/me".to_string();
        saved.request.body = RequestBody::Raw {
            content: r#"{"ok":true}"#.to_string(),
            content_type: RawContentType::Json,
        };

        state.update(cx, |s, cx| {
            s.load_saved_request(Some("col-1".to_string()), &saved, cx);
            assert!(!s.is_dirty());
            assert_eq!(s.active_collection_id(), Some("col-1"));
            assert_eq!(s.active_request_id(), Some(saved.id.as_str()));
            assert_eq!(s.request_name(), "Get Profile");
            assert_eq!(s.to_definition(), saved.request);

            s.set_method(HttpMethod::Delete, cx);
            assert!(s.is_dirty());
        });
    }

    #[gpui::test]
    async fn send_with_context_resolves_variables_and_inherited_bearer(cx: &mut TestAppContext) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let fake = FakeTransport {
            result: Ok(sample_response()),
            captured: captured.clone(),
        };
        cx.set_global(HttpService::new(Arc::new(fake)));

        let state = cx.new(|_| RequestState::new());
        state.update(cx, |s, cx| {
            s.set_url("{{base}}/profile".to_string(), cx);
            s.set_auth(AuthConfig::Inherit, cx);
            let globals = vec![
                Variable::new("base", "https://global.invalid"),
                Variable::new("tok", "abc-123"),
            ];
            let col_vars = vec![Variable::new("base", "https://api.example.com")];
            let ancestors = vec![(
                "Collection: App".to_string(),
                AuthConfig::Bearer {
                    token: "{{tok}}".to_string(),
                },
            )];
            s.send_with_context(&globals, &col_vars, &ancestors, cx);
        });
        cx.run_until_parked();

        let requests = captured.lock().unwrap();
        assert_eq!(requests[0].url, "https://api.example.com/profile");
        assert!(
            requests[0]
                .headers
                .iter()
                .any(|h| h.name == "Authorization" && h.value == "Bearer abc-123")
        );
    }
}
