use url::form_urlencoded;

use crate::models::http::KeyValueItem;

pub fn split_url_parts(raw: &str) -> (&str, Option<&str>, &str) {
    let (without_fragment, fragment) = match raw.find('#') {
        Some(idx) => (&raw[..idx], &raw[idx..]),
        None => (raw, ""),
    };
    match without_fragment.find('?') {
        Some(idx) => (
            &without_fragment[..idx],
            Some(&without_fragment[idx + 1..]),
            fragment,
        ),
        None => (without_fragment, None, fragment),
    }
}

fn decode_query_component(raw: &str) -> String {
    let synthetic = format!("k={raw}");
    form_urlencoded::parse(synthetic.as_bytes())
        .next()
        .map(|(_, value)| value.into_owned())
        .unwrap_or_default()
}

fn encode_plain(raw: &str) -> String {
    form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

pub fn encode_preserving_templates(raw: &str) -> String {
    let mut output = String::with_capacity(raw.len());
    let mut rest = raw;

    while let Some(start) = rest.find("{{") {
        let before = &rest[..start];
        if !before.is_empty() {
            output.push_str(&encode_plain(before));
        }
        let after_open = &rest[start + 2..];
        if let Some(end) = after_open.find("}}") {
            output.push_str(&rest[start..start + 2 + end + 2]);
            rest = &after_open[end + 2..];
        } else {
            output.push_str(&encode_plain(&rest[start..]));
            return output;
        }
    }

    if !rest.is_empty() {
        output.push_str(&encode_plain(rest));
    }
    output
}

fn parse_raw_pairs(query: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for segment in query.split('&') {
        if segment.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = match segment.split_once('=') {
            Some((k, v)) => (k, v),
            None => (segment, ""),
        };
        pairs.push((
            decode_query_component(raw_key),
            decode_query_component(raw_value),
        ));
    }
    pairs
}

pub fn parse_query_params(
    raw: &str,
    existing: &[KeyValueItem],
    alloc_id: &mut dyn FnMut() -> String,
) -> Vec<KeyValueItem> {
    let (_, query, _) = split_url_parts(raw);
    let parsed = query.map(parse_raw_pairs).unwrap_or_default();
    let mut parsed_iter = parsed.into_iter();
    let mut result = Vec::new();

    for item in existing {
        if !item.enabled {
            result.push(item.clone());
        } else if let Some((key, value)) = parsed_iter.next() {
            result.push(KeyValueItem {
                id: item.id.clone(),
                key,
                value,
                enabled: true,
            });
        }
    }

    for (key, value) in parsed_iter {
        result.push(KeyValueItem::new(alloc_id(), key, value));
    }

    result
}

pub fn apply_query_params(raw: &str, params: &[KeyValueItem]) -> String {
    let (base, _, fragment) = split_url_parts(raw);
    let mut encoded_pairs = Vec::new();

    for item in params {
        if !item.enabled || item.key.is_empty() {
            continue;
        }
        let key = encode_preserving_templates(&item.key);
        let value = encode_preserving_templates(&item.value);
        if value.is_empty() {
            encoded_pairs.push(key);
        } else {
            encoded_pairs.push(format!("{key}={value}"));
        }
    }

    if encoded_pairs.is_empty() {
        format!("{base}{fragment}")
    } else {
        format!("{base}?{}{fragment}", encoded_pairs.join("&"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id_gen() -> impl FnMut() -> String {
        let mut next = 0u64;
        move || {
            next += 1;
            format!("kv-{next}")
        }
    }

    #[test]
    fn parses_url_without_query_and_with_fragment_before_question() {
        let mut alloc = id_gen();
        assert!(parse_query_params("https://example.com/users", &[], &mut alloc).is_empty());
        assert!(
            parse_query_params("https://example.com/users#top?ignored=1", &[], &mut alloc)
                .is_empty()
        );
    }

    #[test]
    fn parses_multiple_duplicate_and_empty_params_with_fragment() {
        let mut alloc = id_gen();
        let params = parse_query_params(
            "https://example.com/search?tag=rust&tag=gpui&flag&q=hello+world#results",
            &[],
            &mut alloc,
        );
        assert_eq!(params.len(), 4);
        assert_eq!((params[0].key.as_str(), params[0].value.as_str()), ("tag", "rust"));
        assert_eq!((params[1].key.as_str(), params[1].value.as_str()), ("tag", "gpui"));
        assert_eq!((params[2].key.as_str(), params[2].value.as_str()), ("flag", ""));
        assert_eq!(
            (params[3].key.as_str(), params[3].value.as_str()),
            ("q", "hello world")
        );
    }

    #[test]
    fn preserves_template_placeholders_on_parse_and_apply() {
        let mut alloc = id_gen();
        let url = "{{base_url}}/users?token={{tok}}&q=hello world#sec";
        let params = parse_query_params(url, &[], &mut alloc);
        assert_eq!(params[0].key, "token");
        assert_eq!(params[0].value, "{{tok}}");
        assert_eq!(params[1].key, "q");
        assert_eq!(params[1].value, "hello world");

        let rebuilt = apply_query_params(url, &params);
        assert_eq!(rebuilt, "{{base_url}}/users?token={{tok}}&q=hello+world#sec");
        assert!(!rebuilt.contains("%7B%7B"));
    }

    #[test]
    fn preserves_disabled_rows_and_reuses_enabled_ids() {
        let mut alloc = id_gen();
        let existing = vec![
            KeyValueItem::new("id-a", "page", "1"),
            KeyValueItem {
                id: "id-disabled".to_string(),
                key: "debug".to_string(),
                value: "true".to_string(),
                enabled: false,
            },
        ];
        let updated = parse_query_params(
            "https://example.com/list?page=2&limit=50",
            &existing,
            &mut alloc,
        );
        assert_eq!(updated.len(), 3);
        assert_eq!(updated[0].id, "id-a");
        assert_eq!(updated[0].value, "2");
        assert_eq!(updated[1].id, "id-disabled");
        assert!(!updated[1].enabled);
        assert_eq!(updated[2].key, "limit");
        assert_eq!(updated[2].value, "50");
    }

    #[test]
    fn apply_removes_query_mark_when_no_active_params_and_keeps_fragment() {
        let params = vec![KeyValueItem {
            id: "id-1".to_string(),
            key: "debug".to_string(),
            value: "1".to_string(),
            enabled: false,
        }];
        assert_eq!(
            apply_query_params("https://example.com/api?debug=1#end", &params),
            "https://example.com/api#end"
        );
    }
}
