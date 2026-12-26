use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::Global;
use reqwest::Method;

use crate::models::http::{
    FormDataFieldType, HttpHeader, HttpMethod, HttpRequestData, HttpResponseData, RequestBody,
    RequestError,
};

pub trait HttpTransport: Send + Sync {
    fn send(&self, request: HttpRequestData) -> Result<HttpResponseData, RequestError>;
}

fn has_content_type_header(headers: &[HttpHeader]) -> bool {
    headers
        .iter()
        .any(|header| header.name.eq_ignore_ascii_case("content-type"))
}

pub fn build_graphql_payload(query: &str, variables: &str) -> Result<Vec<u8>, RequestError> {
    let payload = if variables.trim().is_empty() {
        serde_json::json!({ "query": query })
    } else {
        let parsed: serde_json::Value = serde_json::from_str(variables)
            .map_err(|err| RequestError::InvalidBody(format!("Invalid GraphQL variables JSON: {err}")))?;
        serde_json::json!({ "query": query, "variables": parsed })
    };
    serde_json::to_vec(&payload)
        .map_err(|err| RequestError::InvalidBody(format!("Failed to serialize GraphQL payload: {err}")))
}

fn apply_body(
    mut builder: reqwest::RequestBuilder,
    body: RequestBody,
    has_content_type: bool,
) -> Result<reqwest::RequestBuilder, RequestError> {
    match body {
        RequestBody::None => Ok(builder),
        RequestBody::Raw {
            content,
            content_type,
        } => {
            if !has_content_type {
                builder = builder.header("content-type", content_type.mime_type());
            }
            Ok(builder.body(content.into_bytes()))
        }
        RequestBody::FormUrlEncoded(items) => {
            let mut serializer = url::form_urlencoded::Serializer::new(String::new());
            for item in items.into_iter().filter(|item| item.is_active()) {
                serializer.append_pair(item.key.trim(), &item.value);
            }
            if !has_content_type {
                builder = builder.header("content-type", "application/x-www-form-urlencoded");
            }
            Ok(builder.body(serializer.finish()))
        }
        RequestBody::FormData(fields) => {
            let mut form = reqwest::multipart::Form::new();
            for field in fields.into_iter().filter(|field| field.is_active()) {
                let key = field.key.trim().to_string();
                match field.field_type {
                    FormDataFieldType::Text => {
                        form = form.text(key, field.value);
                    }
                    FormDataFieldType::File => {
                        if field.value.trim().is_empty() {
                            return Err(RequestError::InvalidBody(format!(
                                "No file selected for form-data field '{key}'"
                            )));
                        }
                        let path = PathBuf::from(&field.value);
                        let bytes = std::fs::read(&path).map_err(|err| {
                            RequestError::InvalidBody(format!(
                                "Failed to read file '{}': {err}",
                                path.display()
                            ))
                        })?;
                        let file_name = path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("file")
                            .to_string();
                        let part = reqwest::multipart::Part::bytes(bytes).file_name(file_name);
                        form = form.part(key, part);
                    }
                }
            }
            Ok(builder.multipart(form))
        }
        RequestBody::Binary { file_path } => {
            if let Some(path) = file_path {
                let bytes = std::fs::read(&path).map_err(|err| {
                    RequestError::InvalidBody(format!(
                        "Failed to read binary file '{}': {err}",
                        path.display()
                    ))
                })?;
                if !has_content_type {
                    builder = builder.header("content-type", "application/octet-stream");
                }
                Ok(builder.body(bytes))
            } else {
                Ok(builder)
            }
        }
        RequestBody::GraphQL { query, variables } => {
            let payload = build_graphql_payload(&query, &variables)?;
            if !has_content_type {
                builder = builder.header("content-type", "application/json");
            }
            Ok(builder.body(payload))
        }
    }
}

pub fn normalize_url(raw: &str) -> Result<String, RequestError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(RequestError::InvalidUrl("URL cannot be empty".to_string()));
    }
    if let Some(idx) = trimmed.find("://") {
        let scheme = trimmed[..idx].to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(RequestError::InvalidUrl(format!(
                "Unsupported scheme: {scheme}"
            )));
        }
        return Ok(trimmed.to_string());
    }
    Ok(format!("http://{trimmed}"))
}

fn to_reqwest_method(method: HttpMethod) -> Method {
    match method {
        HttpMethod::Get => Method::GET,
        HttpMethod::Post => Method::POST,
        HttpMethod::Put => Method::PUT,
        HttpMethod::Patch => Method::PATCH,
        HttpMethod::Delete => Method::DELETE,
        HttpMethod::Head => Method::HEAD,
        HttpMethod::Options => Method::OPTIONS,
    }
}

pub struct ReqwestTransport {
    client: reqwest::Client,
    runtime: tokio::runtime::Runtime,
}

impl ReqwestTransport {
    pub fn new() -> Result<Self, RequestError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|err| RequestError::Network(err.to_string()))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|err| RequestError::Network(err.to_string()))?;
        Ok(Self { client, runtime })
    }
}

impl HttpTransport for ReqwestTransport {
    fn send(&self, request: HttpRequestData) -> Result<HttpResponseData, RequestError> {
        let url = normalize_url(&request.url)?;
        let method = to_reqwest_method(request.method);
        let client = self.client.clone();
        let headers = request.headers;
        let body = request.body;

        self.runtime.block_on(async move {
            let has_content_type = has_content_type_header(&headers);
            let mut builder = client.request(method, &url);
            for header in headers {
                builder = builder.header(&header.name, &header.value);
            }
            builder = apply_body(builder, body, has_content_type)?;

            let start = Instant::now();
            let response = builder
                .send()
                .await
                .map_err(|err| RequestError::Network(err.to_string()))?;

            let status = response.status();
            let status_code = status.as_u16();
            let status_text = status.canonical_reason().unwrap_or("").to_string();
            let response_headers = response
                .headers()
                .iter()
                .map(|(name, value)| HttpHeader {
                    name: name.as_str().to_string(),
                    value: value.to_str().unwrap_or("").to_string(),
                })
                .collect();

            let bytes = response
                .bytes()
                .await
                .map_err(|err| RequestError::Network(err.to_string()))?;
            let duration_ms = start.elapsed().as_millis() as u64;
            let body_bytes = bytes.to_vec();
            let size_bytes = body_bytes.len();
            let body_text = String::from_utf8_lossy(&body_bytes).into_owned();

            Ok(HttpResponseData {
                status: status_code,
                status_text,
                headers: response_headers,
                body_bytes,
                body_text,
                duration_ms,
                size_bytes,
            })
        })
    }
}

#[derive(Clone)]
pub struct HttpService {
    transport: Arc<dyn HttpTransport>,
}

impl Global for HttpService {}

impl HttpService {
    pub fn new(transport: Arc<dyn HttpTransport>) -> Self {
        Self { transport }
    }

    pub fn default_reqwest() -> Result<Self, RequestError> {
        let transport = ReqwestTransport::new()?;
        Ok(Self::new(Arc::new(transport)))
    }

    pub fn send(&self, request: HttpRequestData) -> Result<HttpResponseData, RequestError> {
        self.transport.send(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn normalize_url_handles_schemes_and_errors() {
        assert!(matches!(
            normalize_url("   "),
            Err(RequestError::InvalidUrl(_))
        ));
        assert_eq!(
            normalize_url("example.com/api").unwrap(),
            "http://example.com/api"
        );
        assert_eq!(
            normalize_url("http://example.com").unwrap(),
            "http://example.com"
        );
        assert_eq!(
            normalize_url("https://example.com/v1").unwrap(),
            "https://example.com/v1"
        );
        assert!(matches!(
            normalize_url("ftp://example.com/file"),
            Err(RequestError::InvalidUrl(_))
        ));
    }

    #[test]
    fn reqwest_transport_executes_get_and_post() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (server_uri, _server) = rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/hello"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .insert_header("x-custom", "rustman")
                        .set_body_string(r#"{"ok":true}"#),
                )
                .mount(&server)
                .await;
            Mock::given(method("POST"))
                .and(path("/items"))
                .respond_with(ResponseTemplate::new(201).set_body_string("created"))
                .mount(&server)
                .await;
            (server.uri(), server)
        });

        let transport = ReqwestTransport::new().unwrap();

        let get_resp = transport
            .send(HttpRequestData {
                method: HttpMethod::Get,
                url: format!("{server_uri}/hello"),
                headers: Vec::new(),
                body: RequestBody::None,
            })
            .unwrap();
        assert_eq!(get_resp.status, 200);
        assert_eq!(get_resp.body_text, r#"{"ok":true}"#);
        assert!(
            get_resp
                .headers
                .iter()
                .any(|h| h.name.eq_ignore_ascii_case("x-custom") && h.value == "rustman")
        );

        let post_resp = transport
            .send(HttpRequestData {
                method: HttpMethod::Post,
                url: format!("{server_uri}/items"),
                headers: Vec::new(),
                body: RequestBody::Raw {
                    content: "payload".to_string(),
                    content_type: crate::models::http::RawContentType::Text,
                },
            })
            .unwrap();
        assert_eq!(post_resp.status, 201);
        assert_eq!(post_resp.body_text, "created");
    }

    #[test]
    fn reqwest_transport_rejects_invalid_url() {
        let transport = ReqwestTransport::new().unwrap();
        let err = transport
            .send(HttpRequestData {
                method: HttpMethod::Get,
                url: "ftp://invalid.local".to_string(),
                headers: Vec::new(),
                body: RequestBody::None,
            })
            .unwrap_err();
        assert!(matches!(err, RequestError::InvalidUrl(_)));
    }

    #[test]
    fn reqwest_transport_sends_custom_headers_and_query_params() {
        use wiremock::matchers::{header, query_param};

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (server_uri, _server) = rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/search"))
                .and(query_param("page", "2"))
                .and(query_param("limit", "25"))
                .and(header("x-api-key", "secret-123"))
                .respond_with(ResponseTemplate::new(200).set_body_string("matched"))
                .mount(&server)
                .await;
            (server.uri(), server)
        });

        let transport = ReqwestTransport::new().unwrap();
        let response = transport
            .send(HttpRequestData {
                method: HttpMethod::Get,
                url: format!("{server_uri}/search?page=2&limit=25"),
                headers: vec![HttpHeader {
                    name: "x-api-key".to_string(),
                    value: "secret-123".to_string(),
                }],
                body: RequestBody::None,
            })
            .unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body_text, "matched");
    }

    #[test]
    fn reqwest_transport_sends_raw_and_respects_manual_content_type() {
        use wiremock::matchers::{body_string, header};

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (server_uri, _server) = rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/raw-default"))
                .and(header("content-type", "application/json"))
                .and(body_string(r#"{"a":1}"#))
                .respond_with(ResponseTemplate::new(200).set_body_string("default-ok"))
                .mount(&server)
                .await;
            Mock::given(method("POST"))
                .and(path("/raw-override"))
                .and(header("content-type", "application/merge-patch+json"))
                .and(body_string(r#"{"a":2}"#))
                .respond_with(ResponseTemplate::new(200).set_body_string("override-ok"))
                .mount(&server)
                .await;
            (server.uri(), server)
        });

        let transport = ReqwestTransport::new().unwrap();
        let r1 = transport
            .send(HttpRequestData {
                method: HttpMethod::Post,
                url: format!("{server_uri}/raw-default"),
                headers: Vec::new(),
                body: RequestBody::Raw {
                    content: r#"{"a":1}"#.to_string(),
                    content_type: crate::models::http::RawContentType::Json,
                },
            })
            .unwrap();
        assert_eq!(r1.body_text, "default-ok");

        let r2 = transport
            .send(HttpRequestData {
                method: HttpMethod::Post,
                url: format!("{server_uri}/raw-override"),
                headers: vec![HttpHeader {
                    name: "Content-Type".to_string(),
                    value: "application/merge-patch+json".to_string(),
                }],
                body: RequestBody::Raw {
                    content: r#"{"a":2}"#.to_string(),
                    content_type: crate::models::http::RawContentType::Json,
                },
            })
            .unwrap();
        assert_eq!(r2.body_text, "override-ok");
    }

    #[test]
    fn reqwest_transport_sends_form_url_encoded() {
        use crate::models::http::KeyValueItem;
        use wiremock::matchers::{body_string, header};

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (server_uri, _server) = rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/form"))
                .and(header("content-type", "application/x-www-form-urlencoded"))
                .and(body_string("name=alice&role=admin"))
                .respond_with(ResponseTemplate::new(200).set_body_string("form-ok"))
                .mount(&server)
                .await;
            (server.uri(), server)
        });

        let transport = ReqwestTransport::new().unwrap();
        let resp = transport
            .send(HttpRequestData {
                method: HttpMethod::Post,
                url: format!("{server_uri}/form"),
                headers: Vec::new(),
                body: RequestBody::FormUrlEncoded(vec![
                    KeyValueItem::new("1", "name", "alice"),
                    KeyValueItem {
                        id: "2".to_string(),
                        key: "ignored".to_string(),
                        value: "x".to_string(),
                        enabled: false,
                    },
                    KeyValueItem::new("3", "role", "admin"),
                ]),
            })
            .unwrap();
        assert_eq!(resp.body_text, "form-ok");
    }

    #[test]
    fn reqwest_transport_sends_form_data_with_file() {
        use crate::models::http::FormDataField;
        use wiremock::matchers::{body_string_contains, header_regex};

        let tmp_path = std::env::temp_dir().join("rustman_form_data_test.txt");
        std::fs::write(&tmp_path, b"hello-upload").unwrap();

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (server_uri, _server) = rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/upload"))
                .and(header_regex("content-type", "^multipart/form-data;"))
                .and(body_string_contains("hello-upload"))
                .and(body_string_contains("rustman_form_data_test.txt"))
                .and(body_string_contains("desc-value"))
                .respond_with(ResponseTemplate::new(200).set_body_string("upload-ok"))
                .mount(&server)
                .await;
            (server.uri(), server)
        });

        let transport = ReqwestTransport::new().unwrap();
        let resp = transport
            .send(HttpRequestData {
                method: HttpMethod::Post,
                url: format!("{server_uri}/upload"),
                headers: Vec::new(),
                body: RequestBody::FormData(vec![
                    FormDataField::new_text("1", "description", "desc-value"),
                    FormDataField {
                        id: "2".to_string(),
                        key: "file".to_string(),
                        value: tmp_path.to_string_lossy().into_owned(),
                        field_type: FormDataFieldType::File,
                        enabled: true,
                    },
                ]),
            })
            .unwrap();
        std::fs::remove_file(&tmp_path).ok();
        assert_eq!(resp.body_text, "upload-ok");
    }

    #[test]
    fn reqwest_transport_sends_binary_file() {
        use wiremock::matchers::{body_bytes, header};

        let tmp_path = std::env::temp_dir().join("rustman_binary_test.bin");
        let payload = vec![0x00u8, 0x01, 0x02, 0xfe, 0xff];
        std::fs::write(&tmp_path, &payload).unwrap();

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (server_uri, _server) = rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("PUT"))
                .and(path("/blob"))
                .and(header("content-type", "application/octet-stream"))
                .and(body_bytes(payload.clone()))
                .respond_with(ResponseTemplate::new(200).set_body_string("bin-ok"))
                .mount(&server)
                .await;
            (server.uri(), server)
        });

        let transport = ReqwestTransport::new().unwrap();
        let resp = transport
            .send(HttpRequestData {
                method: HttpMethod::Put,
                url: format!("{server_uri}/blob"),
                headers: Vec::new(),
                body: RequestBody::Binary {
                    file_path: Some(tmp_path.clone()),
                },
            })
            .unwrap();
        std::fs::remove_file(&tmp_path).ok();
        assert_eq!(resp.body_text, "bin-ok");
    }

    #[test]
    fn reqwest_transport_sends_graphql_and_rejects_invalid_variables() {
        use wiremock::matchers::{body_json, header};

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (server_uri, _server) = rt.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/graphql"))
                .and(header("content-type", "application/json"))
                .and(body_json(serde_json::json!({
                    "query": "query($id: ID!) { user(id: $id) { name } }",
                    "variables": { "id": "42" }
                })))
                .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"data":{}}"#))
                .mount(&server)
                .await;
            (server.uri(), server)
        });

        let transport = ReqwestTransport::new().unwrap();
        let ok_resp = transport
            .send(HttpRequestData {
                method: HttpMethod::Post,
                url: format!("{server_uri}/graphql"),
                headers: Vec::new(),
                body: RequestBody::GraphQL {
                    query: "query($id: ID!) { user(id: $id) { name } }".to_string(),
                    variables: r#"{"id":"42"}"#.to_string(),
                },
            })
            .unwrap();
        assert_eq!(ok_resp.status, 200);

        let err = transport
            .send(HttpRequestData {
                method: HttpMethod::Post,
                url: format!("{server_uri}/graphql"),
                headers: Vec::new(),
                body: RequestBody::GraphQL {
                    query: "{ ping }".to_string(),
                    variables: "{not-json".to_string(),
                },
            })
            .unwrap_err();
        assert!(matches!(err, RequestError::InvalidBody(_)));
    }
}
