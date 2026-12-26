use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::Value;
use uuid::Uuid;

use crate::models::auth::AuthConfig;
use crate::models::collection::{
    COLLECTION_SCHEMA_VERSION, Collection, CollectionNode, FolderItem, RequestDefinition,
    SavedRequest,
};
use crate::models::http::{
    FormDataField, FormDataFieldType, HttpMethod, KeyValueItem, RawContentType, RequestBody,
};
use crate::models::script::ScriptConfig;
use crate::models::variable::Variable;
use crate::services::url_params;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferError(pub String);

impl fmt::Display for TransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for TransferError {}

fn parse_method(raw: &str) -> HttpMethod {
    match raw.trim().to_ascii_uppercase().as_str() {
        "POST" => HttpMethod::Post,
        "PUT" => HttpMethod::Put,
        "PATCH" => HttpMethod::Patch,
        "DELETE" => HttpMethod::Delete,
        "HEAD" => HttpMethod::Head,
        "OPTIONS" => HttpMethod::Options,
        _ => HttpMethod::Get,
    }
}

fn value_as_string(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn parse_postman_description(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(map)) => value_as_string(map.get("content")),
        _ => String::new(),
    }
}

fn parse_postman_variables(val: Option<&Value>) -> Vec<Variable> {
    let Some(Value::Array(items)) = val else {
        return Vec::new();
    };
    let mut vars = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let key = value_as_string(obj.get("key"));
        if key.trim().is_empty() {
            continue;
        }
        let value = value_as_string(obj.get("value"));
        let disabled = obj
            .get("disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        vars.push(Variable {
            id: Uuid::new_v4().to_string(),
            key,
            value,
            enabled: !disabled,
        });
    }
    vars
}

fn parse_postman_auth(val: Option<&Value>, is_collection: bool) -> AuthConfig {
    let default_auth = if is_collection {
        AuthConfig::None
    } else {
        AuthConfig::Inherit
    };
    let Some(Value::Object(obj)) = val else {
        return default_auth;
    };
    let auth_type = obj
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    match auth_type.as_str() {
        "noauth" => AuthConfig::None,
        "bearer" => {
            let token = match obj.get("bearer") {
                Some(Value::Array(items)) => items
                    .iter()
                    .find(|entry| entry.get("key").and_then(Value::as_str) == Some("token"))
                    .map(|entry| value_as_string(entry.get("value")))
                    .unwrap_or_default(),
                Some(Value::Object(map)) => value_as_string(map.get("token")),
                _ => String::new(),
            };
            AuthConfig::Bearer { token }
        }
        _ => default_auth,
    }
}

fn extract_script_exec(script_val: Option<&Value>) -> String {
    let Some(Value::Object(script)) = script_val else {
        return String::new();
    };
    match script.get("exec") {
        Some(Value::Array(lines)) => lines
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<&str>>()
            .join("\n"),
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

fn parse_postman_events(val: Option<&Value>) -> ScriptConfig {
    let Some(Value::Array(events)) = val else {
        return ScriptConfig::default();
    };
    let mut pre_parts = Vec::new();
    let mut post_parts = Vec::new();
    for event in events {
        let Some(obj) = event.as_object() else {
            continue;
        };
        let listen = obj.get("listen").and_then(Value::as_str).unwrap_or("");
        let code = extract_script_exec(obj.get("script"));
        if code.trim().is_empty() {
            continue;
        }
        match listen {
            "prerequest" => pre_parts.push(code),
            "test" => post_parts.push(code),
            _ => {}
        }
    }
    ScriptConfig {
        pre_request: pre_parts.join("\n"),
        post_response: post_parts.join("\n"),
    }
}

fn parse_postman_kv_array(val: Option<&Value>) -> Vec<KeyValueItem> {
    let Some(Value::Array(items)) = val else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let key = value_as_string(obj.get("key"));
        let value = value_as_string(obj.get("value"));
        let disabled = obj
            .get("disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        result.push(KeyValueItem {
            id: Uuid::new_v4().to_string(),
            key,
            value,
            enabled: !disabled,
        });
    }
    result
}

fn join_string_or_array(val: Option<&Value>, sep: &str) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<&str>>()
            .join(sep),
        _ => String::new(),
    }
}

fn parse_postman_url(val: Option<&Value>) -> (String, Vec<KeyValueItem>) {
    match val {
        Some(Value::String(raw)) => {
            let mut seq = 0u64;
            let mut alloc = || {
                seq += 1;
                format!("kv-{seq}")
            };
            let params = url_params::parse_query_params(raw, &[], &mut alloc);
            (raw.clone(), params)
        }
        Some(Value::Object(obj)) => {
            let raw = value_as_string(obj.get("raw"));
            let has_query_array = matches!(obj.get("query"), Some(Value::Array(_)));
            let query_params = if has_query_array {
                parse_postman_kv_array(obj.get("query"))
            } else {
                Vec::new()
            };
            let url = if !raw.trim().is_empty() {
                raw
            } else {
                let protocol = value_as_string(obj.get("protocol"));
                let host = join_string_or_array(obj.get("host"), ".");
                let path = join_string_or_array(obj.get("path"), "/");
                let mut built = String::new();
                if !protocol.is_empty() {
                    built.push_str(&protocol);
                    built.push_str("://");
                }
                built.push_str(&host);
                if !path.is_empty() {
                    if !path.starts_with('/') {
                        built.push('/');
                    }
                    built.push_str(&path);
                }
                url_params::apply_query_params(&built, &query_params)
            };
            let final_params = if has_query_array {
                query_params
            } else {
                let mut seq = 0u64;
                let mut alloc = || {
                    seq += 1;
                    format!("kv-{seq}")
                };
                url_params::parse_query_params(&url, &[], &mut alloc)
            };
            (url, final_params)
        }
        _ => (String::new(), Vec::new()),
    }
}

fn infer_raw_content_type(body_obj: &serde_json::Map<String, Value>, headers: &[KeyValueItem]) -> RawContentType {
    let language = body_obj
        .get("options")
        .and_then(|o| o.get("raw"))
        .and_then(|r| r.get("language"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    match language.as_str() {
        "json" => return RawContentType::Json,
        "xml" => return RawContentType::Xml,
        "html" => return RawContentType::Html,
        "text" => return RawContentType::Text,
        _ => {}
    }
    if let Some(ct) = headers
        .iter()
        .find(|h| h.is_active() && h.key.eq_ignore_ascii_case("content-type"))
    {
        let lower = ct.value.to_ascii_lowercase();
        if lower.contains("json") {
            return RawContentType::Json;
        }
        if lower.contains("xml") {
            return RawContentType::Xml;
        }
        if lower.contains("html") {
            return RawContentType::Html;
        }
    }
    RawContentType::Text
}

fn parse_postman_body(val: Option<&Value>, headers: &[KeyValueItem]) -> RequestBody {
    let Some(Value::Object(obj)) = val else {
        return RequestBody::None;
    };
    let mode = obj
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    match mode.as_str() {
        "raw" => RequestBody::Raw {
            content: value_as_string(obj.get("raw")),
            content_type: infer_raw_content_type(obj, headers),
        },
        "urlencoded" => RequestBody::FormUrlEncoded(parse_postman_kv_array(obj.get("urlencoded"))),
        "formdata" => {
            let mut fields = Vec::new();
            if let Some(Value::Array(items)) = obj.get("formdata") {
                for item in items {
                    let Some(fobj) = item.as_object() else {
                        continue;
                    };
                    let key = value_as_string(fobj.get("key"));
                    let ftype = fobj
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("text");
                    let (field_type, value) = if ftype == "file" {
                        let src = match fobj.get("src") {
                            Some(Value::String(s)) => s.clone(),
                            Some(Value::Array(arr)) => arr
                                .first()
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            _ => String::new(),
                        };
                        (FormDataFieldType::File, src)
                    } else {
                        (FormDataFieldType::Text, value_as_string(fobj.get("value")))
                    };
                    let disabled = fobj
                        .get("disabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    fields.push(FormDataField {
                        id: Uuid::new_v4().to_string(),
                        key,
                        value,
                        field_type,
                        enabled: !disabled,
                    });
                }
            }
            RequestBody::FormData(fields)
        }
        "file" => {
            let file_path = obj
                .get("file")
                .and_then(|f| f.get("src"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            RequestBody::Binary { file_path }
        }
        "graphql" => {
            let gql = obj.get("graphql").and_then(Value::as_object);
            let query = gql
                .map(|m| value_as_string(m.get("query")))
                .unwrap_or_default();
            let variables = gql
                .map(|m| value_as_string(m.get("variables")))
                .unwrap_or_default();
            RequestBody::GraphQL { query, variables }
        }
        _ => RequestBody::None,
    }
}

fn parse_postman_request_item(item: &serde_json::Map<String, Value>) -> SavedRequest {
    let name = value_as_string(item.get("name"));
    let final_name = if name.trim().is_empty() {
        "Imported Request".to_string()
    } else {
        name
    };
    let scripts = parse_postman_events(item.get("event"));
    let definition = match item.get("request") {
        Some(Value::String(url)) => {
            let (parsed_url, query_params) = parse_postman_url(Some(&Value::String(url.clone())));
            RequestDefinition {
                method: HttpMethod::Get,
                url: parsed_url,
                query_params,
                headers: Vec::new(),
                body: RequestBody::None,
                auth: AuthConfig::Inherit,
                scripts,
            }
        }
        Some(Value::Object(req)) => {
            let method = parse_method(req.get("method").and_then(Value::as_str).unwrap_or("GET"));
            let (url, query_params) = parse_postman_url(req.get("url"));
            let headers = parse_postman_kv_array(req.get("header"));
            let body = parse_postman_body(req.get("body"), &headers);
            let auth = parse_postman_auth(req.get("auth"), false);
            RequestDefinition {
                method,
                url,
                query_params,
                headers,
                body,
                auth,
                scripts,
            }
        }
        _ => RequestDefinition {
            scripts,
            ..RequestDefinition::default()
        },
    };

    SavedRequest {
        id: Uuid::new_v4().to_string(),
        name: final_name,
        request: definition,
    }
}

fn parse_postman_items(items: &[Value]) -> Vec<CollectionNode> {
    let mut nodes = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        if let Some(Value::Array(children)) = obj.get("item")
            && !obj.contains_key("request")
        {
            let name = value_as_string(obj.get("name"));
            let folder_name = if name.trim().is_empty() {
                "Imported Folder".to_string()
            } else {
                name
            };
            nodes.push(CollectionNode::Folder(FolderItem {
                id: Uuid::new_v4().to_string(),
                name: folder_name,
                auth: parse_postman_auth(obj.get("auth"), false),
                scripts: parse_postman_events(obj.get("event")),
                items: parse_postman_items(children),
            }));
        } else if obj.contains_key("request") {
            nodes.push(CollectionNode::Request(parse_postman_request_item(obj)));
        }
    }
    nodes
}

fn parse_postman_collection(root: &serde_json::Map<String, Value>) -> Collection {
    let info = root.get("info").and_then(Value::as_object);
    let name = info
        .map(|i| value_as_string(i.get("name")))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Imported Postman Collection".to_string());
    let description = info
        .map(|i| parse_postman_description(i.get("description")))
        .unwrap_or_default();
    let items = root
        .get("item")
        .and_then(Value::as_array)
        .map(|arr| parse_postman_items(arr))
        .unwrap_or_default();

    Collection {
        id: Uuid::new_v4().to_string(),
        schema_version: COLLECTION_SCHEMA_VERSION,
        name,
        description,
        auth: parse_postman_auth(root.get("auth"), true),
        scripts: parse_postman_events(root.get("event")),
        variables: parse_postman_variables(root.get("variable")),
        items,
    }
}

fn regenerate_node_ids(nodes: &mut [CollectionNode]) {
    for node in nodes {
        match node {
            CollectionNode::Folder(folder) => {
                folder.id = Uuid::new_v4().to_string();
                regenerate_node_ids(&mut folder.items);
            }
            CollectionNode::Request(req) => {
                req.id = Uuid::new_v4().to_string();
            }
        }
    }
}

fn regenerate_collection_ids(col: &mut Collection) {
    col.id = Uuid::new_v4().to_string();
    for var in &mut col.variables {
        var.id = Uuid::new_v4().to_string();
    }
    regenerate_node_ids(&mut col.items);
}

pub fn parse_import_json(raw: &str) -> Result<Collection, TransferError> {
    let value: Value = serde_json::from_str(raw)
        .map_err(|err| TransferError(format!("Invalid JSON file: {err}")))?;

    if let Some(obj) = value.as_object()
        && obj.contains_key("info")
        && matches!(obj.get("item"), Some(Value::Array(_)))
    {
        return Ok(parse_postman_collection(obj));
    }

    if let Ok(mut collection) = serde_json::from_value::<Collection>(value.clone())
        && value.get("items").is_some()
    {
        regenerate_collection_ids(&mut collection);
        return Ok(collection);
    }

    if let Ok(mut request) = serde_json::from_value::<SavedRequest>(value.clone())
        && value.get("request").is_some()
    {
        request.id = Uuid::new_v4().to_string();
        let mut collection = Collection::new(format!("Imported: {}", request.name));
        collection.items.push(CollectionNode::Request(request));
        return Ok(collection);
    }

    Err(TransferError(
        "Unrecognized JSON format. Expected Rustman or Postman Collection v2.1 JSON.".to_string(),
    ))
}

pub fn import_collection_from_path(path: &Path) -> Result<Collection, TransferError> {
    let raw = std::fs::read_to_string(path)
        .map_err(|err| TransferError(format!("Failed to read '{}': {err}", path.display())))?;
    parse_import_json(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_postman_v21_collection_with_scripts_auth_bodies_and_variables() {
        let json = r##"{
            "info": {
                "name": "Demo API",
                "description": { "content": "# Docs" },
                "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
            },
            "auth": {
                "type": "bearer",
                "bearer": [{ "key": "token", "value": "{{jwt}}" }]
            },
            "variable": [
                { "key": "baseUrl", "value": "https://api.example.com" },
                { "key": "old", "value": "x", "disabled": true }
            ],
            "event": [
                { "listen": "prerequest", "script": { "exec": ["console.log('col pre');"] } }
            ],
            "item": [
                {
                    "name": "Auth Folder",
                    "event": [
                        { "listen": "test", "script": { "exec": ["pm.test('ok', () => {});"] } }
                    ],
                    "item": [
                        {
                            "name": "Login",
                            "event": [
                                {
                                    "listen": "test",
                                    "script": {
                                        "exec": [
                                            "const data = pm.response.json();",
                                            "pm.collectionVariables.set('jwt', data.token);"
                                        ]
                                    }
                                }
                            ],
                            "request": {
                                "method": "POST",
                                "header": [{ "key": "X-Client", "value": "rustman" }],
                                "url": {
                                    "raw": "{{baseUrl}}/login?debug=1",
                                    "query": [
                                        { "key": "debug", "value": "1" },
                                        { "key": "skip", "value": "2", "disabled": true }
                                    ]
                                },
                                "body": {
                                    "mode": "raw",
                                    "raw": "{\"user\":\"alice\"}",
                                    "options": { "raw": { "language": "json" } }
                                }
                            }
                        },
                        {
                            "name": "Form Upload",
                            "request": {
                                "method": "PUT",
                                "url": "{{baseUrl}}/upload",
                                "body": {
                                    "mode": "formdata",
                                    "formdata": [
                                        { "key": "title", "value": "doc", "type": "text" },
                                        { "key": "file", "src": "/tmp/a.txt", "type": "file" }
                                    ]
                                }
                            }
                        },
                        {
                            "name": "Encoded",
                            "request": {
                                "method": "POST",
                                "url": "{{baseUrl}}/form",
                                "body": {
                                    "mode": "urlencoded",
                                    "urlencoded": [{ "key": "a", "value": "1" }]
                                }
                            }
                        },
                        {
                            "name": "GQL",
                            "request": {
                                "method": "POST",
                                "url": "{{baseUrl}}/graphql",
                                "auth": { "type": "noauth" },
                                "body": {
                                    "mode": "graphql",
                                    "graphql": {
                                        "query": "{ viewer { id } }",
                                        "variables": "{}"
                                    }
                                }
                            }
                        }
                    ]
                }
            ]
        }"##;

        let col = parse_import_json(json).unwrap();
        assert_eq!(col.name, "Demo API");
        assert_eq!(col.description, "# Docs");
        assert_eq!(
            col.auth,
            AuthConfig::Bearer {
                token: "{{jwt}}".to_string()
            }
        );
        assert_eq!(col.scripts.pre_request, "console.log('col pre');");
        assert_eq!(col.variables.len(), 2);
        assert!(col.variables[0].enabled);
        assert!(!col.variables[1].enabled);

        let CollectionNode::Folder(folder) = &col.items[0] else {
            panic!("expected folder");
        };
        assert_eq!(folder.name, "Auth Folder");
        assert_eq!(folder.scripts.post_response, "pm.test('ok', () => {});");
        assert_eq!(folder.items.len(), 4);

        let CollectionNode::Request(login) = &folder.items[0] else {
            panic!("expected login request");
        };
        assert_eq!(login.request.method, HttpMethod::Post);
        assert_eq!(login.request.query_params.len(), 2);
        assert!(login.request.query_params[0].enabled);
        assert!(!login.request.query_params[1].enabled);
        assert_eq!(
            login.request.scripts.post_response,
            "const data = pm.response.json();\npm.collectionVariables.set('jwt', data.token);"
        );
        assert_eq!(
            login.request.body,
            RequestBody::Raw {
                content: r#"{"user":"alice"}"#.to_string(),
                content_type: RawContentType::Json,
            }
        );

        let CollectionNode::Request(upload) = &folder.items[1] else {
            panic!("expected upload request");
        };
        assert!(matches!(upload.request.body, RequestBody::FormData(_)));

        let CollectionNode::Request(encoded) = &folder.items[2] else {
            panic!("expected urlencoded request");
        };
        assert!(matches!(encoded.request.body, RequestBody::FormUrlEncoded(_)));

        let CollectionNode::Request(gql) = &folder.items[3] else {
            panic!("expected graphql request");
        };
        assert_eq!(gql.request.auth, AuthConfig::None);
        assert!(matches!(gql.request.body, RequestBody::GraphQL { .. }));
    }

    #[test]
    fn imports_rustman_collection_and_single_request_with_fresh_ids() {
        let mut original = Collection::new("Native");
        let original_id = original.id.clone();
        let req = SavedRequest::new("Ping");
        let req_id = req.id.clone();
        let req_json = serde_json::to_string(&req).unwrap();
        original.items.push(CollectionNode::Request(req));
        let col_json = serde_json::to_string(&original).unwrap();

        let imported_col = parse_import_json(&col_json).unwrap();
        assert_eq!(imported_col.name, "Native");
        assert_ne!(imported_col.id, original_id);
        assert_ne!(imported_col.items[0].id(), req_id);

        let imported_req_col = parse_import_json(&req_json).unwrap();
        assert_eq!(imported_req_col.name, "Imported: Ping");
        assert_eq!(imported_req_col.items.len(), 1);
        assert_ne!(imported_req_col.items[0].id(), req_id);
    }

    #[test]
    fn rejects_invalid_or_unrecognized_json() {
        assert!(parse_import_json("not json").is_err());
        assert!(parse_import_json(r#"{"hello":"world"}"#).is_err());
    }
}
