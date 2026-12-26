use std::fmt;
use std::path::PathBuf;

use crate::models::http::{
    FormDataField, FormDataFieldType, HttpMethod, HttpRequestData, KeyValueItem, RawContentType,
    RequestBody,
};

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn generate_curl(request: &HttpRequestData) -> String {
    let mut parts: Vec<String> = vec!["curl".to_string()];
    let has_body = !matches!(request.body, RequestBody::None);
    if request.method != HttpMethod::Get || has_body {
        parts.push(format!("-X {}", request.method.as_str()));
    }
    parts.push(shell_quote(&request.url));

    let has_content_type = request
        .headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("content-type"));

    for header in &request.headers {
        let name = header.name.trim();
        if !name.is_empty() {
            parts.push(format!("-H {}", shell_quote(&format!("{name}: {}", header.value))));
        }
    }

    match &request.body {
        RequestBody::None => {}
        RequestBody::Raw {
            content,
            content_type,
        } => {
            if !has_content_type {
                parts.push(format!(
                    "-H {}",
                    shell_quote(&format!("Content-Type: {}", content_type.mime_type()))
                ));
            }
            if !content.is_empty() {
                parts.push(format!("--data-raw {}", shell_quote(content)));
            }
        }
        RequestBody::FormUrlEncoded(items) => {
            for item in items.iter().filter(|i| i.is_active()) {
                parts.push(format!(
                    "--data-urlencode {}",
                    shell_quote(&format!("{}={}", item.key.trim(), item.value))
                ));
            }
        }
        RequestBody::FormData(fields) => {
            for field in fields.iter().filter(|f| f.is_active()) {
                let rhs = match field.field_type {
                    FormDataFieldType::Text => format!("{}={}", field.key.trim(), field.value),
                    FormDataFieldType::File => format!("{}=@{}", field.key.trim(), field.value),
                };
                parts.push(format!("-F {}", shell_quote(&rhs)));
            }
        }
        RequestBody::Binary { file_path } => {
            if let Some(path) = file_path {
                parts.push(format!(
                    "--data-binary {}",
                    shell_quote(&format!("@{}", path.display()))
                ));
            }
        }
        RequestBody::GraphQL { query, variables } => {
            if !has_content_type {
                parts.push(format!(
                    "-H {}",
                    shell_quote("Content-Type: application/json")
                ));
            }
            let vars_val = if variables.trim().is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_str::<serde_json::Value>(variables)
                    .unwrap_or_else(|_| serde_json::json!({}))
            };
            let payload = serde_json::json!({
                "query": query,
                "variables": vars_val
            });
            if let Ok(raw) = serde_json::to_string(&payload) {
                parts.push(format!("--data-raw {}", shell_quote(&raw)));
            }
        }
    }

    parts.join(" \\\n  ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCurlRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<KeyValueItem>,
    pub body: RequestBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurlParseError(pub String);

impl fmt::Display for CurlParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for CurlParseError {}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn tokenize_shell(input: &str) -> Result<Vec<String>, CurlParseError> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            ' ' | '\t' | '\n' | '\r' => {
                if has_token {
                    tokens.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            '\\' => match chars.peek().copied() {
                Some('\n') => {
                    chars.next();
                }
                Some('\r') => {
                    chars.next();
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                }
                Some(escaped) => {
                    chars.next();
                    current.push(escaped);
                    has_token = true;
                }
                None => {}
            },
            '\'' => {
                has_token = true;
                let mut closed = false;
                for inner in chars.by_ref() {
                    if inner == '\'' {
                        closed = true;
                        break;
                    }
                    current.push(inner);
                }
                if !closed {
                    return Err(CurlParseError("Unterminated single quote".to_string()));
                }
            }
            '$' if chars.peek() == Some(&'\'') => {
                chars.next();
                has_token = true;
                let mut closed = false;
                while let Some(inner) = chars.next() {
                    if inner == '\'' {
                        closed = true;
                        break;
                    }
                    if inner == '\\' {
                        if let Some(esc) = chars.next() {
                            match esc {
                                'n' => current.push('\n'),
                                'r' => current.push('\r'),
                                't' => current.push('\t'),
                                '\\' => current.push('\\'),
                                '\'' => current.push('\''),
                                other => current.push(other),
                            }
                        }
                    } else {
                        current.push(inner);
                    }
                }
                if !closed {
                    return Err(CurlParseError("Unterminated $'...' quote".to_string()));
                }
            }
            '"' => {
                has_token = true;
                let mut closed = false;
                while let Some(inner) = chars.next() {
                    if inner == '"' {
                        closed = true;
                        break;
                    }
                    if inner == '\\' {
                        if let Some(esc) = chars.next() {
                            match esc {
                                '"' | '\\' | '$' | '`' => current.push(esc),
                                'n' => current.push('\n'),
                                'r' => current.push('\r'),
                                't' => current.push('\t'),
                                other => {
                                    current.push('\\');
                                    current.push(other);
                                }
                            }
                        }
                    } else {
                        current.push(inner);
                    }
                }
                if !closed {
                    return Err(CurlParseError("Unterminated double quote".to_string()));
                }
            }
            other => {
                current.push(other);
                has_token = true;
            }
        }
    }

    if has_token {
        tokens.push(current);
    }
    Ok(tokens)
}

fn parse_method(value: &str) -> Result<HttpMethod, CurlParseError> {
    match value.trim().to_ascii_uppercase().as_str() {
        "GET" => Ok(HttpMethod::Get),
        "POST" => Ok(HttpMethod::Post),
        "PUT" => Ok(HttpMethod::Put),
        "PATCH" => Ok(HttpMethod::Patch),
        "DELETE" => Ok(HttpMethod::Delete),
        "HEAD" => Ok(HttpMethod::Head),
        "OPTIONS" => Ok(HttpMethod::Options),
        other => Err(CurlParseError(format!("Unsupported HTTP method: {other}"))),
    }
}

fn next_arg<'a>(
    tokens: &'a [String],
    idx: &mut usize,
    flag: &str,
) -> Result<&'a str, CurlParseError> {
    *idx += 1;
    tokens
        .get(*idx)
        .map(String::as_str)
        .ok_or_else(|| CurlParseError(format!("Missing value for flag {flag}")))
}

fn detect_content_type(headers: &[KeyValueItem]) -> Option<String> {
    headers
        .iter()
        .find(|h| h.key.eq_ignore_ascii_case("content-type"))
        .map(|h| h.value.to_ascii_lowercase())
}

fn format_json_if_valid(raw: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    serde_json::to_string_pretty(&value).ok()
}

pub fn parse_curl(input: &str) -> Result<ParsedCurlRequest, CurlParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CurlParseError("Paste a cURL command first".to_string()));
    }
    let tokens = tokenize_shell(trimmed)?;
    if tokens.is_empty() {
        return Err(CurlParseError("Empty cURL command".to_string()));
    }

    let mut idx = if tokens[0].eq_ignore_ascii_case("curl") {
        1
    } else {
        0
    };

    let mut explicit_method: Option<HttpMethod> = None;
    let mut force_get = false;
    let mut url: Option<String> = None;
    let mut headers: Vec<KeyValueItem> = Vec::new();
    let mut raw_data: Vec<String> = Vec::new();
    let mut url_encoded: Vec<KeyValueItem> = Vec::new();
    let mut form_fields: Vec<FormDataField> = Vec::new();
    let mut binary_path: Option<PathBuf> = None;
    let mut next_id = 0u64;
    let mut alloc_id = || {
        next_id += 1;
        format!("curl-{next_id}")
    };

    while idx < tokens.len() {
        let token = tokens[idx].as_str();
        match token {
            "-X" | "--request" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                explicit_method = Some(parse_method(val)?);
            }
            t if t.starts_with("-X") && t.len() > 2 => {
                explicit_method = Some(parse_method(&t[2..])?);
            }
            "-H" | "--header" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                if let Some((name, value)) = val.split_once(':') {
                    headers.push(KeyValueItem::new(
                        alloc_id(),
                        name.trim(),
                        value.trim(),
                    ));
                }
            }
            "-A" | "--user-agent" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                headers.push(KeyValueItem::new(alloc_id(), "User-Agent", val));
            }
            "-b" | "--cookie" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                headers.push(KeyValueItem::new(alloc_id(), "Cookie", val));
            }
            "-u" | "--user" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                let encoded = encode_base64(val.as_bytes());
                headers.push(KeyValueItem::new(
                    alloc_id(),
                    "Authorization",
                    format!("Basic {encoded}"),
                ));
            }
            "--url" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                url = Some(val.to_string());
            }
            "-G" | "--get" => {
                force_get = true;
            }
            "--json" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                if detect_content_type(&headers).is_none() {
                    headers.push(KeyValueItem::new(
                        alloc_id(),
                        "Content-Type",
                        "application/json",
                    ));
                }
                if !headers.iter().any(|h| h.key.eq_ignore_ascii_case("accept")) {
                    headers.push(KeyValueItem::new(alloc_id(), "Accept", "application/json"));
                }
                raw_data.push(val.to_string());
            }
            "-d" | "--data" | "--data-raw" | "--data-ascii" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                raw_data.push(val.to_string());
            }
            "--data-binary" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                if let Some(path) = val.strip_prefix('@') {
                    binary_path = Some(PathBuf::from(path));
                } else {
                    raw_data.push(val.to_string());
                }
            }
            "--data-urlencode" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                let (k, v) = val.split_once('=').unwrap_or((val, ""));
                url_encoded.push(KeyValueItem::new(alloc_id(), k, v));
            }
            "-F" | "--form" => {
                let val = next_arg(&tokens, &mut idx, token)?;
                if let Some((k, v)) = val.split_once('=') {
                    if let Some(path) = v.strip_prefix('@') {
                        form_fields.push(FormDataField {
                            id: alloc_id(),
                            key: k.to_string(),
                            value: path.to_string(),
                            field_type: FormDataFieldType::File,
                            enabled: true,
                        });
                    } else {
                        form_fields.push(FormDataField::new_text(alloc_id(), k, v));
                    }
                }
            }
            "-o" | "--output" | "-m" | "--max-time" | "--connect-timeout" | "--proxy" | "-x" => {
                let _ = next_arg(&tokens, &mut idx, token)?;
            }
            "-i" | "-s" | "-S" | "-L" | "-k" | "-v" | "--compressed" | "--location"
            | "--silent" | "--insecure" | "--include" | "--show-error" | "--verbose" => {}
            other if other.starts_with('-') => {}
            other => {
                if url.is_none() {
                    url = Some(other.to_string());
                }
            }
        }
        idx += 1;
    }

    let mut final_url = url.ok_or_else(|| CurlParseError("No URL found in cURL command".to_string()))?;
    let has_body_input = !raw_data.is_empty()
        || !url_encoded.is_empty()
        || !form_fields.is_empty()
        || binary_path.is_some();

    let method = if let Some(explicit) = explicit_method {
        explicit
    } else if force_get {
        HttpMethod::Get
    } else if has_body_input {
        HttpMethod::Post
    } else {
        HttpMethod::Get
    };

    let body = if force_get && (!raw_data.is_empty() || !url_encoded.is_empty()) {
        let mut qs_parts = raw_data.clone();
        for item in &url_encoded {
            qs_parts.push(format!("{}={}", item.key, item.value));
        }
        let sep = if final_url.contains('?') { '&' } else { '?' };
        final_url = format!("{final_url}{sep}{}", qs_parts.join("&"));
        RequestBody::None
    } else if !form_fields.is_empty() {
        RequestBody::FormData(form_fields)
    } else if binary_path.is_some() {
        RequestBody::Binary {
            file_path: binary_path,
        }
    } else if !url_encoded.is_empty() {
        RequestBody::FormUrlEncoded(url_encoded)
    } else if !raw_data.is_empty() {
        let joined = raw_data.join("&");
        let ct_header = detect_content_type(&headers).unwrap_or_default();
        if ct_header.contains("application/x-www-form-urlencoded") {
            let items = url::form_urlencoded::parse(joined.as_bytes())
                .map(|(k, v)| KeyValueItem::new(alloc_id(), k.into_owned(), v.into_owned()))
                .collect();
            RequestBody::FormUrlEncoded(items)
        } else {
            let content_type = if ct_header.contains("json") {
                RawContentType::Json
            } else if ct_header.contains("xml") {
                RawContentType::Xml
            } else if ct_header.contains("html") {
                RawContentType::Html
            } else if joined.trim_start().starts_with('{') || joined.trim_start().starts_with('[') {
                RawContentType::Json
            } else {
                RawContentType::Text
            };
            let content = if content_type == RawContentType::Json {
                format_json_if_valid(&joined).unwrap_or(joined)
            } else {
                joined
            };
            RequestBody::Raw {
                content,
                content_type,
            }
        }
    } else {
        RequestBody::None
    };

    Ok(ParsedCurlRequest {
        method,
        url: final_url,
        headers,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiline_get_with_headers() {
        let cmd = "curl -i \\\n  -H \"Accept: application/json\" \\\n  -H 'X-Trace: 123' \\\n  https://api.example.com/users?page=2";
        let parsed = parse_curl(cmd).unwrap();
        assert_eq!(parsed.method, HttpMethod::Get);
        assert_eq!(parsed.url, "https://api.example.com/users?page=2");
        assert_eq!(parsed.headers.len(), 2);
        assert_eq!(parsed.headers[0].key, "Accept");
        assert_eq!(parsed.headers[0].value, "application/json");
        assert_eq!(parsed.body, RequestBody::None);
    }

    #[test]
    fn parses_post_json_with_ansi_c_quotes() {
        let cmd = r#"curl -X POST https://api.example.com/users -H "Content-Type: application/json" --data-raw $'{"name":"Alice","age":30}'"#;
        let parsed = parse_curl(cmd).unwrap();
        assert_eq!(parsed.method, HttpMethod::Post);
        assert_eq!(
            parsed.body,
            RequestBody::Raw {
                content: "{\n  \"name\": \"Alice\",\n  \"age\": 30\n}".to_string(),
                content_type: RawContentType::Json,
            }
        );
    }

    #[test]
    fn parses_form_data_url_encoded_binary_and_json_flag() {
        let fd = parse_curl(r#"curl -F "name=test" -F "avatar=@/tmp/a.png" https://example.com/up"#)
            .unwrap();
        assert_eq!(fd.method, HttpMethod::Post);
        match fd.body {
            RequestBody::FormData(fields) => {
                assert_eq!(fields.len(), 2);
                assert_eq!(fields[0].field_type, FormDataFieldType::Text);
                assert_eq!(fields[1].field_type, FormDataFieldType::File);
                assert_eq!(fields[1].value, "/tmp/a.png");
            }
            other => panic!("expected FormData, got {other:?}"),
        }

        let ue = parse_curl(
            r#"curl --data-urlencode "a=1" --data-urlencode "b=hello world" https://example.com/form"#,
        )
        .unwrap();
        match ue.body {
            RequestBody::FormUrlEncoded(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!(items[1].value, "hello world");
            }
            other => panic!("expected FormUrlEncoded, got {other:?}"),
        }

        let bin =
            parse_curl(r#"curl --data-binary @/tmp/payload.bin https://example.com/blob"#).unwrap();
        assert_eq!(
            bin.body,
            RequestBody::Binary {
                file_path: Some(PathBuf::from("/tmp/payload.bin")),
            }
        );

        let js = parse_curl(r#"curl --json '{"x":1}' https://example.com/j"#).unwrap();
        assert_eq!(js.method, HttpMethod::Post);
        assert!(
            js.headers
                .iter()
                .any(|h| h.key == "Content-Type" && h.value == "application/json")
        );
    }

    #[test]
    fn rejects_empty_or_url_less_curl() {
        assert!(parse_curl("   ").is_err());
        assert!(parse_curl("curl -X GET").is_err());
        assert!(tokenize_shell("curl 'unterminated").is_err());
    }

    #[test]
    fn generate_curl_includes_credentials_body_and_round_trips() {
        use crate::models::http::HttpHeader;

        let req = HttpRequestData {
            method: HttpMethod::Post,
            url: "https://api.example.com/items".to_string(),
            headers: vec![
                HttpHeader {
                    name: "Authorization".to_string(),
                    value: "Bearer live-secret".to_string(),
                },
                HttpHeader {
                    name: "X-Note".to_string(),
                    value: "it's ok".to_string(),
                },
            ],
            body: RequestBody::Raw {
                content: r#"{"name":"alice"}"#.to_string(),
                content_type: RawContentType::Json,
            },
        };

        let cmd = generate_curl(&req);
        assert!(cmd.contains("Authorization: Bearer live-secret"));
        assert!(cmd.contains("Content-Type: application/json"));
        let reparsed = parse_curl(&cmd).unwrap();
        assert_eq!(reparsed.method, HttpMethod::Post);
        assert_eq!(reparsed.url, "https://api.example.com/items");
        assert!(
            reparsed
                .headers
                .iter()
                .any(|h| h.key == "Authorization" && h.value == "Bearer live-secret")
        );
        assert!(
            reparsed
                .headers
                .iter()
                .any(|h| h.key == "X-Note" && h.value == "it's ok")
        );

        let gql_req = HttpRequestData {
            method: HttpMethod::Post,
            url: "https://api.example.com/graphql".to_string(),
            headers: Vec::new(),
            body: RequestBody::GraphQL {
                query: "{ viewer { id } }".to_string(),
                variables: r#"{"id":1}"#.to_string(),
            },
        };
        let gql_cmd = generate_curl(&gql_req);
        assert!(gql_cmd.contains("viewer"));
        assert!(gql_cmd.contains("variables"));
    }
}
