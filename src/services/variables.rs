use std::collections::{HashMap, HashSet};

use crate::models::auth::AuthConfig;
use crate::models::collection::RequestDefinition;
use crate::models::http::{
    FormDataField, FormDataFieldType, HttpHeader, HttpRequestData, KeyValueItem, RequestBody,
};
use crate::models::variable::Variable;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectiveAuth {
    None,
    Bearer(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAuth {
    pub auth: EffectiveAuth,
    pub inherited_from: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableScopeKind {
    Collection,
    Global,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableSuggestion {
    pub key: String,
    pub value: String,
    pub scope: VariableScopeKind,
}

pub fn collect_variable_suggestions(
    globals: &[Variable],
    collection_vars: &[Variable],
    query: &str,
) -> Vec<VariableSuggestion> {
    let query_lower = query.trim().to_lowercase();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut suggestions = Vec::new();

    for var in collection_vars.iter().filter(|v| v.is_active()) {
        let key = var.key.trim();
        if seen.insert(key) {
            suggestions.push(VariableSuggestion {
                key: key.to_string(),
                value: var.value.clone(),
                scope: VariableScopeKind::Collection,
            });
        }
    }
    for var in globals.iter().filter(|v| v.is_active()) {
        let key = var.key.trim();
        if seen.insert(key) {
            suggestions.push(VariableSuggestion {
                key: key.to_string(),
                value: var.value.clone(),
                scope: VariableScopeKind::Global,
            });
        }
    }

    if !query_lower.is_empty() {
        suggestions.retain(|s| s.key.to_lowercase().contains(&query_lower));
    }

    suggestions.sort_by(|a, b| {
        let a_lower = a.key.to_lowercase();
        let b_lower = b.key.to_lowercase();
        let a_prefix = !query_lower.is_empty() && a_lower.starts_with(&query_lower);
        let b_prefix = !query_lower.is_empty() && b_lower.starts_with(&query_lower);
        b_prefix
            .cmp(&a_prefix)
            .then_with(|| a_lower.cmp(&b_lower))
    });

    suggestions
}

pub fn resolve_template(
    input: &str,
    globals: &[Variable],
    collection_vars: &[Variable],
) -> (String, Vec<String>) {
    let mut map: HashMap<&str, &str> = HashMap::new();
    for var in globals.iter().filter(|v| v.is_active()) {
        map.insert(var.key.trim(), var.value.as_str());
    }
    for var in collection_vars.iter().filter(|v| v.is_active()) {
        map.insert(var.key.trim(), var.value.as_str());
    }

    let mut output = String::with_capacity(input.len());
    let mut missing = Vec::new();
    let mut rest = input;

    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("}}") else {
            output.push_str(&rest[start..]);
            return (output, missing);
        };
        let key = after_open[..end].trim();
        if let Some(value) = map.get(key) {
            output.push_str(value);
        } else {
            output.push_str(&rest[start..start + 2 + end + 2]);
            if !key.is_empty() && !missing.iter().any(|m| m == key) {
                missing.push(key.to_string());
            }
        }
        rest = &after_open[end + 2..];
    }

    output.push_str(rest);
    (output, missing)
}

pub fn resolve_effective_auth(
    ancestors: &[(String, AuthConfig)],
    request_auth: &AuthConfig,
) -> ResolvedAuth {
    match request_auth {
        AuthConfig::None => ResolvedAuth {
            auth: EffectiveAuth::None,
            inherited_from: None,
        },
        AuthConfig::Bearer { token } => ResolvedAuth {
            auth: EffectiveAuth::Bearer(token.clone()),
            inherited_from: None,
        },
        AuthConfig::Inherit => {
            for (label, config) in ancestors.iter().rev() {
                match config {
                    AuthConfig::Inherit => continue,
                    AuthConfig::None => {
                        return ResolvedAuth {
                            auth: EffectiveAuth::None,
                            inherited_from: Some(label.clone()),
                        };
                    }
                    AuthConfig::Bearer { token } => {
                        return ResolvedAuth {
                            auth: EffectiveAuth::Bearer(token.clone()),
                            inherited_from: Some(label.clone()),
                        };
                    }
                }
            }
            ResolvedAuth {
                auth: EffectiveAuth::None,
                inherited_from: None,
            }
        }
    }
}

pub fn build_raw_request(def: &RequestDefinition) -> HttpRequestData {
    let headers: Vec<HttpHeader> = def
        .headers
        .iter()
        .filter(|h| h.is_active())
        .map(|h| HttpHeader {
            name: h.key.trim().to_string(),
            value: h.value.clone(),
        })
        .collect();
    HttpRequestData {
        method: def.method,
        url: def.url.clone(),
        headers,
        body: def.body.clone(),
    }
}

pub fn finalize_request_for_send(
    raw: &HttpRequestData,
    request_auth: &AuthConfig,
    globals: &[Variable],
    collection_vars: &[Variable],
    ancestors: &[(String, AuthConfig)],
) -> HttpRequestData {
    let resolve = |text: &str| resolve_template(text, globals, collection_vars).0;

    let url = resolve(&raw.url);
    let mut headers: Vec<HttpHeader> = raw
        .headers
        .iter()
        .filter(|h| !h.name.trim().is_empty())
        .map(|h| HttpHeader {
            name: resolve(h.name.trim()),
            value: resolve(&h.value),
        })
        .collect();

    let resolved_auth = resolve_effective_auth(ancestors, request_auth);
    let has_auth_header = headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("authorization"));
    if !has_auth_header
        && let EffectiveAuth::Bearer(raw_token) = resolved_auth.auth
    {
        let token = resolve(&raw_token);
        if !token.trim().is_empty() {
            headers.push(HttpHeader {
                name: "Authorization".to_string(),
                value: format!("Bearer {}", token.trim()),
            });
        }
    }

    let body = match &raw.body {
        RequestBody::None => RequestBody::None,
        RequestBody::Raw {
            content,
            content_type,
        } => RequestBody::Raw {
            content: resolve(content),
            content_type: *content_type,
        },
        RequestBody::FormUrlEncoded(items) => RequestBody::FormUrlEncoded(
            items
                .iter()
                .map(|item| KeyValueItem {
                    id: item.id.clone(),
                    key: resolve(&item.key),
                    value: resolve(&item.value),
                    enabled: item.enabled,
                })
                .collect(),
        ),
        RequestBody::FormData(fields) => RequestBody::FormData(
            fields
                .iter()
                .map(|field| FormDataField {
                    id: field.id.clone(),
                    key: resolve(&field.key),
                    value: if field.field_type == FormDataFieldType::Text {
                        resolve(&field.value)
                    } else {
                        field.value.clone()
                    },
                    field_type: field.field_type,
                    enabled: field.enabled,
                })
                .collect(),
        ),
        RequestBody::Binary { file_path } => RequestBody::Binary {
            file_path: file_path.clone(),
        },
        RequestBody::GraphQL { query, variables } => RequestBody::GraphQL {
            query: resolve(query),
            variables: resolve(variables),
        },
    };

    HttpRequestData {
        method: raw.method,
        url,
        headers,
        body,
    }
}

#[cfg(test)]
pub fn resolve_request_for_send(
    def: &RequestDefinition,
    globals: &[Variable],
    collection_vars: &[Variable],
    ancestors: &[(String, AuthConfig)],
) -> HttpRequestData {
    let raw = build_raw_request(def);
    finalize_request_for_send(&raw, &def.auth, globals, collection_vars, ancestors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::http::{HttpMethod, RawContentType};

    #[test]
    fn resolve_template_prefers_collection_and_reports_missing() {
        let globals = vec![
            Variable::new("base_url", "https://global.example.com"),
            Variable::new("env", "global"),
            Variable {
                id: "off".to_string(),
                key: "disabled".to_string(),
                value: "ignored".to_string(),
                enabled: false,
            },
        ];
        let col_vars = vec![Variable::new("base_url", "https://col.example.com")];

        let (resolved, missing) = resolve_template(
            "{{base_url}}/{{ env }}/{{disabled}}/{{missing}}",
            &globals,
            &col_vars,
        );
        assert_eq!(
            resolved,
            "https://col.example.com/global/{{disabled}}/{{missing}}"
        );
        assert_eq!(missing, vec!["disabled", "missing"]);
    }

    #[test]
    fn resolve_effective_auth_walks_ancestors_and_respects_override() {
        let ancestors = vec![
            (
                "Collection: API".to_string(),
                AuthConfig::Bearer {
                    token: "col-tok".to_string(),
                },
            ),
            ("Folder: Public".to_string(), AuthConfig::Inherit),
        ];

        let inherited = resolve_effective_auth(&ancestors, &AuthConfig::Inherit);
        assert_eq!(inherited.auth, EffectiveAuth::Bearer("col-tok".to_string()));
        assert_eq!(inherited.inherited_from.as_deref(), Some("Collection: API"));

        let none_override = resolve_effective_auth(&ancestors, &AuthConfig::None);
        assert_eq!(none_override.auth, EffectiveAuth::None);
        assert!(none_override.inherited_from.is_none());

        let req_override = resolve_effective_auth(
            &ancestors,
            &AuthConfig::Bearer {
                token: "req-tok".to_string(),
            },
        );
        assert_eq!(req_override.auth, EffectiveAuth::Bearer("req-tok".to_string()));
        assert!(req_override.inherited_from.is_none());
    }

    #[test]
    fn resolve_request_interpolates_url_body_and_injects_inherited_bearer() {
        let globals = vec![Variable::new("token", "jwt-999")];
        let col_vars = vec![Variable::new("host", "https://api.local")];
        let ancestors = vec![(
            "Collection: Main".to_string(),
            AuthConfig::Bearer {
                token: "{{token}}".to_string(),
            },
        )];
        let def = RequestDefinition {
            method: HttpMethod::Post,
            url: "{{host}}/users".to_string(),
            query_params: Vec::new(),
            headers: vec![KeyValueItem::new("h1", "X-Host", "{{host}}")],
            body: RequestBody::Raw {
                content: r#"{"source":"{{host}}"}"#.to_string(),
                content_type: RawContentType::Json,
            },
            auth: AuthConfig::Inherit,
            scripts: crate::models::script::ScriptConfig::default(),
        };

        let req = resolve_request_for_send(&def, &globals, &col_vars, &ancestors);
        assert_eq!(req.url, "https://api.local/users");
        assert!(
            req.headers
                .iter()
                .any(|h| h.name == "Authorization" && h.value == "Bearer jwt-999")
        );
        assert_eq!(
            req.body,
            RequestBody::Raw {
                content: r#"{"source":"https://api.local"}"#.to_string(),
                content_type: RawContentType::Json,
            }
        );

        let mut manual_def = def;
        manual_def.headers.push(KeyValueItem::new(
            "h2",
            "Authorization",
            "Bearer manual-override",
        ));
        let manual_req = resolve_request_for_send(&manual_def, &globals, &col_vars, &ancestors);
        let auth_headers: Vec<&str> = manual_req
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case("authorization"))
            .map(|h| h.value.as_str())
            .collect();
        assert_eq!(auth_headers, vec!["Bearer manual-override"]);
    }

    #[test]
    fn collect_variable_suggestions_prefers_collection_filters_and_sorts() {
        let globals = vec![
            Variable::new("API_URL", "https://global.example.com"),
            Variable::new("MY_API_KEY", "g-key"),
            Variable::new("OTHER", "ignored"),
            Variable {
                id: "disabled".to_string(),
                key: "API_OFF".to_string(),
                value: "off".to_string(),
                enabled: false,
            },
        ];
        let col_vars = vec![Variable::new("API_URL", "https://col.example.com")];

        let suggestions = collect_variable_suggestions(&globals, &col_vars, "api");
        assert_eq!(suggestions.len(), 2);
        assert_eq!(suggestions[0].key, "API_URL");
        assert_eq!(suggestions[0].value, "https://col.example.com");
        assert_eq!(suggestions[0].scope, VariableScopeKind::Collection);
        assert_eq!(suggestions[1].key, "MY_API_KEY");
        assert_eq!(suggestions[1].scope, VariableScopeKind::Global);
    }
}
