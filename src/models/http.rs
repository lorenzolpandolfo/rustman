use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HttpMethod {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl HttpMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
            Self::Options => "OPTIONS",
        }
    }

    pub fn all() -> &'static [HttpMethod] {
        &[
            Self::Get,
            Self::Post,
            Self::Put,
            Self::Patch,
            Self::Delete,
            Self::Head,
            Self::Options,
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpHeader {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyValueItem {
    pub id: String,
    pub key: String,
    pub value: String,
    pub enabled: bool,
}

impl KeyValueItem {
    pub fn new(id: impl Into<String>, key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            key: key.into(),
            value: value.into(),
            enabled: true,
        }
    }

    pub fn is_active(&self) -> bool {
        self.enabled && !self.key.trim().is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RawContentType {
    #[default]
    Json,
    Text,
    Xml,
    Html,
}

impl RawContentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Text => "Text",
            Self::Xml => "XML",
            Self::Html => "HTML",
        }
    }

    pub fn mime_type(&self) -> &'static str {
        match self {
            Self::Json => "application/json",
            Self::Text => "text/plain",
            Self::Xml => "application/xml",
            Self::Html => "text/html",
        }
    }

    pub fn all() -> &'static [RawContentType] {
        &[Self::Json, Self::Text, Self::Xml, Self::Html]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FormDataFieldType {
    #[default]
    Text,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormDataField {
    pub id: String,
    pub key: String,
    pub value: String,
    pub field_type: FormDataFieldType,
    pub enabled: bool,
}

impl FormDataField {
    pub fn new_text(
        id: impl Into<String>,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            key: key.into(),
            value: value.into(),
            field_type: FormDataFieldType::Text,
            enabled: true,
        }
    }

    pub fn is_active(&self) -> bool {
        self.enabled && !self.key.trim().is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RequestBodyKind {
    #[default]
    None,
    FormData,
    FormUrlEncoded,
    Raw,
    Binary,
    GraphQL,
}

impl RequestBodyKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "None",
            Self::FormData => "form-data",
            Self::FormUrlEncoded => "x-www-form-urlencoded",
            Self::Raw => "raw",
            Self::Binary => "binary",
            Self::GraphQL => "GraphQL",
        }
    }

    pub fn all() -> &'static [RequestBodyKind] {
        &[
            Self::None,
            Self::FormData,
            Self::FormUrlEncoded,
            Self::Raw,
            Self::Binary,
            Self::GraphQL,
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RequestBody {
    #[default]
    None,
    FormData(Vec<FormDataField>),
    FormUrlEncoded(Vec<KeyValueItem>),
    Raw {
        content: String,
        content_type: RawContentType,
    },
    Binary {
        file_path: Option<PathBuf>,
    },
    GraphQL {
        query: String,
        variables: String,
    },
}

impl RequestBody {
    pub fn kind(&self) -> RequestBodyKind {
        match self {
            Self::None => RequestBodyKind::None,
            Self::FormData(_) => RequestBodyKind::FormData,
            Self::FormUrlEncoded(_) => RequestBodyKind::FormUrlEncoded,
            Self::Raw { .. } => RequestBodyKind::Raw,
            Self::Binary { .. } => RequestBodyKind::Binary,
            Self::GraphQL { .. } => RequestBodyKind::GraphQL,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpRequestData {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<HttpHeader>,
    #[serde(default)]
    pub body: RequestBody,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpResponseData {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<HttpHeader>,
    pub body_bytes: Vec<u8>,
    pub body_text: String,
    pub duration_ms: u64,
    pub size_bytes: usize,
}

impl HttpResponseData {
    pub fn formatted_body(&self) -> String {
        match serde_json::from_str::<serde_json::Value>(&self.body_text) {
            Ok(value) => serde_json::to_string_pretty(&value).unwrap_or_else(|_| self.body_text.clone()),
            Err(_) => self.body_text.clone(),
        }
    }

    pub fn formatted_size(&self) -> String {
        if self.size_bytes < 1024 {
            format!("{} B", self.size_bytes)
        } else if self.size_bytes < 1024 * 1024 {
            format!("{:.1} KB", self.size_bytes as f64 / 1024.0)
        } else {
            format!("{:.2} MB", self.size_bytes as f64 / (1024.0 * 1024.0))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    InvalidUrl(String),
    InvalidBody(String),
    Network(String),
    Cancelled,
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl(msg) => write!(f, "Invalid URL: {msg}"),
            Self::InvalidBody(msg) => write!(f, "Invalid body: {msg}"),
            Self::Network(msg) => write!(f, "Network error: {msg}"),
            Self::Cancelled => write!(f, "Request cancelled"),
        }
    }
}

impl std::error::Error for RequestError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_method_strings_match_verbs() {
        assert_eq!(HttpMethod::Get.as_str(), "GET");
        assert_eq!(HttpMethod::Post.as_str(), "POST");
        assert_eq!(HttpMethod::Put.as_str(), "PUT");
        assert_eq!(HttpMethod::Patch.as_str(), "PATCH");
        assert_eq!(HttpMethod::Delete.as_str(), "DELETE");
        assert_eq!(HttpMethod::Head.as_str(), "HEAD");
        assert_eq!(HttpMethod::Options.as_str(), "OPTIONS");
        assert_eq!(HttpMethod::all().len(), 7);
    }

    #[test]
    fn formatted_body_pretty_prints_json_and_preserves_plain_text() {
        let json_response = HttpResponseData {
            status: 200,
            status_text: "OK".to_string(),
            headers: Vec::new(),
            body_bytes: br#"{"a":1,"b":"two"}"#.to_vec(),
            body_text: r#"{"a":1,"b":"two"}"#.to_string(),
            duration_ms: 12,
            size_bytes: 17,
        };
        assert_eq!(
            json_response.formatted_body(),
            "{\n  \"a\": 1,\n  \"b\": \"two\"\n}"
        );

        let text_response = HttpResponseData {
            status: 200,
            status_text: "OK".to_string(),
            headers: Vec::new(),
            body_bytes: b"hello world".to_vec(),
            body_text: "hello world".to_string(),
            duration_ms: 5,
            size_bytes: 11,
        };
        assert_eq!(text_response.formatted_body(), "hello world");
    }

    #[test]
    fn formatted_size_scales_units() {
        let make = |size_bytes| HttpResponseData {
            status: 200,
            status_text: "OK".to_string(),
            headers: Vec::new(),
            body_bytes: Vec::new(),
            body_text: String::new(),
            duration_ms: 1,
            size_bytes,
        };
        assert_eq!(make(512).formatted_size(), "512 B");
        assert_eq!(make(1536).formatted_size(), "1.5 KB");
        assert_eq!(make(2 * 1024 * 1024).formatted_size(), "2.00 MB");
    }

    #[test]
    fn key_value_item_active_checks_enabled_and_trimmed_key() {
        let mut item = KeyValueItem::new("kv-1", "Accept", "application/json");
        assert!(item.is_active());
        item.enabled = false;
        assert!(!item.is_active());
        item.enabled = true;
        item.key = "   ".to_string();
        assert!(!item.is_active());
    }

    #[test]
    fn raw_content_type_maps_labels_and_mimes() {
        assert_eq!(RawContentType::Json.as_str(), "JSON");
        assert_eq!(RawContentType::Json.mime_type(), "application/json");
        assert_eq!(RawContentType::Text.mime_type(), "text/plain");
        assert_eq!(RawContentType::Xml.mime_type(), "application/xml");
        assert_eq!(RawContentType::Html.mime_type(), "text/html");
        assert_eq!(RawContentType::all().len(), 4);
    }

    #[test]
    fn form_data_field_active_and_request_body_kind_match() {
        let mut field = FormDataField::new_text("f-1", "name", "alice");
        assert!(field.is_active());
        field.enabled = false;
        assert!(!field.is_active());
        field.enabled = true;
        field.key = " ".to_string();
        assert!(!field.is_active());

        assert_eq!(RequestBody::None.kind(), RequestBodyKind::None);
        assert_eq!(RequestBody::FormData(Vec::new()).kind(), RequestBodyKind::FormData);
        assert_eq!(
            RequestBody::FormUrlEncoded(Vec::new()).kind(),
            RequestBodyKind::FormUrlEncoded
        );
        assert_eq!(
            RequestBody::Raw {
                content: String::new(),
                content_type: RawContentType::Json,
            }
            .kind(),
            RequestBodyKind::Raw
        );
        assert_eq!(
            RequestBody::Binary { file_path: None }.kind(),
            RequestBodyKind::Binary
        );
        assert_eq!(
            RequestBody::GraphQL {
                query: String::new(),
                variables: String::new(),
            }
            .kind(),
            RequestBodyKind::GraphQL
        );
    }
}
