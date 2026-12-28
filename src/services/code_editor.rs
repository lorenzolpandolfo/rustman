use std::collections::{HashMap, HashSet};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxTokenKind {
    Plain,
    JsonKey,
    JsonString,
    JsonNumber,
    JsonBool,
    JsonNull,
    Punctuation,
    JsKeyword,
    JsComment,
    JsFunction,
    JsBuiltin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxSpan {
    pub range: Range<usize>,
    pub kind: SyntaxTokenKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateVarSpan {
    pub range: Range<usize>,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateTrigger {
    pub replace_range: Range<usize>,
    pub query: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Whitespace,
    Word,
    Punct,
}

fn char_class(ch: char) -> CharClass {
    if ch.is_whitespace() {
        CharClass::Whitespace
    } else if ch.is_alphanumeric() || ch == '_' {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

pub fn prev_word_boundary(text: &str, offset: usize) -> usize {
    let mut pos = offset.min(text.len());
    while let Some((idx, ch)) = text[..pos].char_indices().next_back() {
        if char_class(ch) == CharClass::Whitespace {
            pos = idx;
        } else {
            break;
        }
    }
    let Some((_, first_ch)) = text[..pos].char_indices().next_back() else {
        return 0;
    };
    let target_class = char_class(first_ch);
    while let Some((idx, ch)) = text[..pos].char_indices().next_back() {
        if char_class(ch) == target_class {
            pos = idx;
        } else {
            break;
        }
    }
    pos
}

pub fn next_word_boundary(text: &str, offset: usize) -> usize {
    let mut pos = offset.min(text.len());
    while let Some(ch) = text[pos..].chars().next() {
        if char_class(ch) == CharClass::Whitespace {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    let Some(first_ch) = text[pos..].chars().next() else {
        return text.len();
    };
    let target_class = char_class(first_ch);
    while let Some(ch) = text[pos..].chars().next() {
        if char_class(ch) == target_class {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    pos
}

pub fn find_template_var_spans(line: &str) -> Vec<TemplateVarSpan> {
    let mut spans = Vec::new();
    let mut pos = 0;
    while pos < line.len() {
        let Some(rel_open) = line[pos..].find("{{") else {
            break;
        };
        let open = pos + rel_open;
        let inner_start = open + 2;
        let Some(rel_close) = line[inner_start..].find("}}") else {
            break;
        };
        let close = inner_start + rel_close;
        let inner = &line[inner_start..close];
        if inner.contains('{') || inner.contains('}') || inner.contains('\n') {
            pos = inner_start;
            continue;
        }
        let name = inner.trim();
        if !name.is_empty() {
            spans.push(TemplateVarSpan {
                range: open..(close + 2),
                name: name.to_string(),
            });
            pos = close + 2;
        } else {
            pos = close + 2;
        }
    }
    spans
}

pub fn word_range_at(text: &str, offset: usize) -> Range<usize> {
    if text.is_empty() {
        return 0..0;
    }
    let clamped = offset.min(text.len());
    let (char_start, ch) = if clamped < text.len()
        && let Some(c) = text[clamped..].chars().next()
        && c != '\n'
    {
        (clamped, c)
    } else if let Some((prev_idx, prev_ch)) = text[..clamped].char_indices().next_back()
        && prev_ch != '\n'
    {
        (prev_idx, prev_ch)
    } else {
        return clamped..clamped;
    };

    let char_end = char_start + ch.len_utf8();
    match char_class(ch) {
        CharClass::Word => {
            let mut start = char_start;
            while let Some((idx, prev)) = text[..start].char_indices().next_back() {
                if char_class(prev) == CharClass::Word {
                    start = idx;
                } else {
                    break;
                }
            }
            let mut end = char_end;
            while let Some(next) = text[end..].chars().next() {
                if char_class(next) == CharClass::Word {
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            start..end
        }
        CharClass::Whitespace => {
            let mut start = char_start;
            while let Some((idx, prev)) = text[..start].char_indices().next_back() {
                if prev.is_whitespace() && prev != '\n' {
                    start = idx;
                } else {
                    break;
                }
            }
            let mut end = char_end;
            while let Some(next) = text[end..].chars().next() {
                if next.is_whitespace() && next != '\n' {
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            start..end
        }
        CharClass::Punct => char_start..char_end,
    }
}

pub fn find_template_trigger(text: &str, cursor: usize) -> Option<TemplateTrigger> {
    let clamped = cursor.min(text.len());
    let (line_start, line_end) = line_bounds_at(text, clamped);
    let before = &text[line_start..clamped];
    let rel_open = before.rfind("{{")?;
    let open_start = line_start + rel_open;
    let after_open = &text[open_start + 2..clamped];
    if after_open
        .chars()
        .any(|c| matches!(c, '}' | '{' | '\n' | '/' | '?' | '&' | '='))
    {
        return None;
    }
    let mut scan = clamped;
    while scan < line_end {
        let Some(ch) = text[scan..line_end].chars().next() else {
            break;
        };
        if matches!(ch, '}' | '{' | '\n' | '/' | '?' | '&' | '=') {
            break;
        }
        scan += ch.len_utf8();
    }
    let replace_end = if text[scan..line_end].starts_with("}}") {
        scan + 2
    } else {
        clamped
    };
    Some(TemplateTrigger {
        replace_range: open_start..replace_end,
        query: after_open.trim().to_string(),
    })
}

pub fn matching_closing_char(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '{' => Some('}'),
        '[' => Some(']'),
        '"' => Some('"'),
        _ => None,
    }
}

pub fn is_closing_char(ch: char) -> bool {
    matches!(ch, ')' | '}' | ']' | '"')
}

pub fn smart_insert(text: &str, range: Range<usize>, inserted: &str) -> (String, usize) {
    let mut chars = inserted.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        if !range.is_empty() {
            if let Some(closer) = matching_closing_char(ch) {
                let selected = &text[range.clone()];
                let updated = format!(
                    "{}{}{}{}{}",
                    &text[..range.start],
                    ch,
                    selected,
                    closer,
                    &text[range.end..]
                );
                let cursor = range.end + ch.len_utf8() + closer.len_utf8();
                return (updated, cursor);
            }
        } else {
            let next_char = text[range.end..].chars().next();
            if is_closing_char(ch) && next_char == Some(ch) {
                return (text.to_string(), range.end + ch.len_utf8());
            }
            if let Some(closer) = matching_closing_char(ch) {
                let prev_char = text[..range.start].chars().next_back();
                let should_close = if ch == '"' {
                    !matches!(prev_char, Some(p) if p.is_alphanumeric() || p == '\\' || p == '_')
                } else {
                    true
                };
                if should_close {
                    let updated = format!(
                        "{}{}{}{}",
                        &text[..range.start],
                        ch,
                        closer,
                        &text[range.end..]
                    );
                    let cursor = range.start + ch.len_utf8();
                    return (updated, cursor);
                }
            }
        }
    }

    let updated = format!("{}{}{}", &text[..range.start], inserted, &text[range.end..]);
    let cursor = range.start + inserted.len();
    (updated, cursor)
}

pub fn smart_backspace_range(text: &str, cursor: usize) -> Range<usize> {
    let clamped = cursor.min(text.len());
    let Some((prev_idx, prev_ch)) = text[..clamped].char_indices().next_back() else {
        return 0..0;
    };
    if let Some(expected_closer) = matching_closing_char(prev_ch)
        && let Some(next_ch) = text[clamped..].chars().next()
        && next_ch == expected_closer
    {
        return prev_idx..clamped + next_ch.len_utf8();
    }
    prev_idx..clamped
}

pub fn line_bounds_at(text: &str, offset: usize) -> (usize, usize) {
    let clamped = offset.min(text.len());
    let start = text[..clamped].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let end = text[clamped..]
        .find('\n')
        .map(|i| clamped + i)
        .unwrap_or(text.len());
    (start, end)
}

pub fn line_copy_text(text: &str, offset: usize) -> String {
    let (start, end) = line_bounds_at(text, offset);
    format!("{}\n", &text[start..end])
}

pub fn line_cut_range(text: &str, offset: usize) -> Range<usize> {
    let (start, end) = line_bounds_at(text, offset);
    if end < text.len() {
        start..end + 1
    } else if start > 0 {
        start - 1..end
    } else {
        0..text.len()
    }
}

fn line_index_for_offset(lines: &[&str], offset: usize) -> usize {
    let mut pos = 0;
    for (idx, line) in lines.iter().enumerate() {
        let end = pos + line.len();
        if offset >= pos && offset <= end {
            return idx;
        }
        pos = end + 1;
    }
    lines.len().saturating_sub(1)
}

fn selected_line_span(lines: &[&str], selection: &Range<usize>) -> (usize, usize) {
    let first = line_index_for_offset(lines, selection.start);
    let effective_end = if !selection.is_empty() && selection.end > selection.start {
        let mut pos = 0;
        let mut adjust = selection.end;
        for line in lines {
            if pos == selection.end && pos > 0 {
                adjust = selection.end - 1;
                break;
            }
            pos += line.len() + 1;
        }
        adjust
    } else {
        selection.end
    };
    let last = line_index_for_offset(lines, effective_end).max(first);
    (first, last)
}

pub fn move_lines_up(text: &str, selection: Range<usize>) -> Option<(String, Range<usize>)> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    let (first, last) = selected_line_span(&lines, &selection);
    if first == 0 {
        return None;
    }
    let shift = lines[first - 1].len() + 1;
    let moved_above = lines.remove(first - 1);
    lines.insert(last, moved_above);
    let updated = lines.join("\n");
    Some((
        updated,
        selection.start.saturating_sub(shift)..selection.end.saturating_sub(shift),
    ))
}

pub fn move_lines_down(text: &str, selection: Range<usize>) -> Option<(String, Range<usize>)> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    let (first, last) = selected_line_span(&lines, &selection);
    if last + 1 >= lines.len() {
        return None;
    }
    let shift = lines[last + 1].len() + 1;
    let moved_below = lines.remove(last + 1);
    lines.insert(first, moved_below);
    let updated = lines.join("\n");
    let max_len = updated.len();
    Some((
        updated,
        (selection.start + shift).min(max_len)..(selection.end + shift).min(max_len),
    ))
}

pub fn find_all_matches(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let hay: Vec<(usize, char)> = text
        .char_indices()
        .flat_map(|(byte_idx, ch)| ch.to_lowercase().map(move |lower| (byte_idx, lower)))
        .collect();
    let mut matches = Vec::new();
    let mut idx = 0;
    while idx + needle.len() <= hay.len() {
        let mut ok = true;
        for j in 0..needle.len() {
            if hay[idx + j].1 != needle[j] {
                ok = false;
                break;
            }
        }
        if ok {
            let start = hay[idx].0;
            let end = if idx + needle.len() < hay.len() {
                hay[idx + needle.len()].0
            } else {
                text.len()
            };
            matches.push(start..end);
            idx += needle.len();
        } else {
            idx += 1;
        }
    }
    matches
}

fn leading_indent(line: &str) -> &str {
    let end = line
        .char_indices()
        .find(|(_, ch)| *ch != ' ' && *ch != '\t')
        .map(|(idx, _)| idx)
        .unwrap_or(line.len());
    &line[..end]
}

pub fn smart_newline(text: &str, range: Range<usize>) -> (String, usize) {
    let (line_start, _) = line_bounds_at(text, range.start);
    let indent = leading_indent(&text[line_start..range.start]);
    let prev_non_space = text[..range.start].trim_end_matches([' ', '\t']).chars().next_back();
    let next_char = text[range.end..].chars().next();

    let is_between_pair = matches!(
        (prev_non_space, next_char),
        (Some('{'), Some('}')) | (Some('['), Some(']')) | (Some('('), Some(')'))
    );
    let is_after_open = matches!(prev_non_space, Some('{') | Some('[') | Some('('));

    let (inserted, cursor_offset_in_inserted) = if is_between_pair {
        let mid = format!("\n{indent}  ");
        let len = mid.len();
        (format!("{mid}\n{indent}"), len)
    } else if is_after_open {
        let next = format!("\n{indent}  ");
        let len = next.len();
        (next, len)
    } else {
        let next = format!("\n{indent}");
        let len = next.len();
        (next, len)
    };

    let updated = format!("{}{}{}", &text[..range.start], inserted, &text[range.end..]);
    (updated, range.start + cursor_offset_in_inserted)
}

pub fn insert_tab(text: &str, range: Range<usize>) -> (String, usize) {
    let updated = format!("{}  {}", &text[..range.start], &text[range.end..]);
    (updated, range.start + 2)
}

pub fn remove_indent_on_line(text: &str, cursor: usize) -> (String, usize) {
    let (line_start, line_end) = line_bounds_at(text, cursor);
    let line = &text[line_start..line_end];
    let remove_bytes = if line.starts_with('\t') {
        1
    } else if line.starts_with("  ") {
        2
    } else if line.starts_with(' ') {
        1
    } else {
        return (text.to_string(), cursor);
    };

    let updated = format!(
        "{}{}",
        &text[..line_start],
        &text[line_start + remove_bytes..]
    );
    let new_cursor = if cursor <= line_start {
        cursor
    } else if cursor <= line_start + remove_bytes {
        line_start
    } else {
        cursor - remove_bytes
    };
    (updated, new_cursor)
}

fn scan_quoted_string_end(line: &str, open_quote: usize) -> Option<usize> {
    let mut escaped = false;
    for (rel_idx, ch) in line[open_quote + 1..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '"' {
            return Some(open_quote + 1 + rel_idx + 1);
        }
    }
    None
}

pub fn find_quoted_field_span(text: &str, cursor: usize) -> Option<Range<usize>> {
    let clamped = cursor.min(text.len());
    let (line_start, line_end) = line_bounds_at(text, clamped);
    let line = &text[line_start..line_end];
    let local_cursor = clamped - line_start;

    let mut pos = 0;
    while pos < line.len() {
        let Some(rel_open) = line[pos..].find('"') else {
            break;
        };
        let open = pos + rel_open;
        let Some(end) = scan_quoted_string_end(line, open) else {
            break;
        };
        if local_cursor >= open && local_cursor <= end {
            return Some((line_start + open)..(line_start + end));
        }
        pos = end;
    }
    None
}

pub fn tokenize_json_line(line: &str) -> Vec<SyntaxSpan> {
    if line.is_empty() {
        return Vec::new();
    }

    let mut spans = Vec::new();
    let mut pos = 0;

    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();

        if ch == '"' {
            let end = scan_quoted_string_end(line, pos).unwrap_or(line.len());
            let is_key = end < line.len() && line[end..].trim_start().starts_with(':');
            let kind = if is_key {
                SyntaxTokenKind::JsonKey
            } else {
                SyntaxTokenKind::JsonString
            };
            spans.push(SyntaxSpan {
                range: pos..end,
                kind,
            });
            pos = end;
            continue;
        }

        if matches!(ch, '{' | '}' | '[' | ']' | ':' | ',') {
            let end = pos + ch.len_utf8();
            spans.push(SyntaxSpan {
                range: pos..end,
                kind: SyntaxTokenKind::Punctuation,
            });
            pos = end;
            continue;
        }

        if ch == '-' || ch.is_ascii_digit() {
            let mut end = pos + ch.len_utf8();
            let mut matched_digit = ch.is_ascii_digit();
            while end < line.len() {
                let next = line[end..].chars().next().unwrap();
                if next.is_ascii_digit() {
                    matched_digit = true;
                    end += 1;
                } else if matches!(next, '.' | 'e' | 'E' | '+' | '-') && matched_digit {
                    end += 1;
                } else {
                    break;
                }
            }
            let kind = if matched_digit {
                SyntaxTokenKind::JsonNumber
            } else {
                SyntaxTokenKind::Plain
            };
            spans.push(SyntaxSpan {
                range: pos..end,
                kind,
            });
            pos = end;
            continue;
        }

        if line[pos..].starts_with("true") && is_word_boundary(line, pos + 4) {
            spans.push(SyntaxSpan {
                range: pos..pos + 4,
                kind: SyntaxTokenKind::JsonBool,
            });
            pos += 4;
            continue;
        }
        if line[pos..].starts_with("false") && is_word_boundary(line, pos + 5) {
            spans.push(SyntaxSpan {
                range: pos..pos + 5,
                kind: SyntaxTokenKind::JsonBool,
            });
            pos += 5;
            continue;
        }
        if line[pos..].starts_with("null") && is_word_boundary(line, pos + 4) {
            spans.push(SyntaxSpan {
                range: pos..pos + 4,
                kind: SyntaxTokenKind::JsonNull,
            });
            pos += 4;
            continue;
        }

        let start = pos;
        pos += ch.len_utf8();
        while pos < line.len() {
            let next = line[pos..].chars().next().unwrap();
            if matches!(next, '"' | '{' | '}' | '[' | ']' | ':' | ',' | '-')
                || next.is_ascii_digit()
                || (line[pos..].starts_with("true") && is_word_boundary(line, pos + 4))
                || (line[pos..].starts_with("false") && is_word_boundary(line, pos + 5))
                || (line[pos..].starts_with("null") && is_word_boundary(line, pos + 4))
            {
                break;
            }
            pos += next.len_utf8();
        }
        spans.push(SyntaxSpan {
            range: start..pos,
            kind: SyntaxTokenKind::Plain,
        });
    }

    spans
}

fn is_word_boundary(line: &str, idx: usize) -> bool {
    match line[idx..].chars().next() {
        None => true,
        Some(ch) => !(ch.is_alphanumeric() || ch == '_'),
    }
}

fn is_js_ident_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_' || ch == '$'
}

fn is_js_ident_continue(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

fn scan_delimited_string_end(line: &str, open_pos: usize, quote: char) -> usize {
    let mut escaped = false;
    for (rel_idx, ch) in line[open_pos + quote.len_utf8()..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == quote {
            return open_pos + quote.len_utf8() + rel_idx + ch.len_utf8();
        }
    }
    line.len()
}

fn classify_js_ident(ident: &str, rest: &str) -> SyntaxTokenKind {
    if matches!(
        ident,
        "const"
            | "let"
            | "var"
            | "function"
            | "return"
            | "if"
            | "else"
            | "for"
            | "while"
            | "do"
            | "switch"
            | "case"
            | "break"
            | "continue"
            | "try"
            | "catch"
            | "finally"
            | "throw"
            | "new"
            | "typeof"
            | "instanceof"
            | "in"
            | "of"
            | "async"
            | "await"
            | "class"
            | "extends"
            | "import"
            | "export"
            | "from"
            | "default"
            | "this"
    ) {
        return SyntaxTokenKind::JsKeyword;
    }
    if matches!(ident, "true" | "false") {
        return SyntaxTokenKind::JsonBool;
    }
    if matches!(ident, "null" | "undefined") {
        return SyntaxTokenKind::JsonNull;
    }
    if matches!(
        ident,
        "pm" | "console"
            | "JSON"
            | "Object"
            | "Array"
            | "Math"
            | "Date"
            | "RegExp"
            | "Promise"
            | "Error"
            | "Number"
            | "String"
            | "Boolean"
    ) {
        return SyntaxTokenKind::JsBuiltin;
    }
    if rest.trim_start().starts_with('(') {
        return SyntaxTokenKind::JsFunction;
    }
    SyntaxTokenKind::Plain
}

pub fn tokenize_js_line(line: &str) -> Vec<SyntaxSpan> {
    if line.is_empty() {
        return Vec::new();
    }

    let mut spans = Vec::new();
    let mut pos = 0;

    while pos < line.len() {
        let rest = &line[pos..];
        if rest.starts_with("//") {
            spans.push(SyntaxSpan {
                range: pos..line.len(),
                kind: SyntaxTokenKind::JsComment,
            });
            break;
        }
        if rest.starts_with("/*") {
            let end = rest[2..]
                .find("*/")
                .map(|rel| pos + 2 + rel + 2)
                .unwrap_or(line.len());
            spans.push(SyntaxSpan {
                range: pos..end,
                kind: SyntaxTokenKind::JsComment,
            });
            pos = end;
            continue;
        }

        let ch = rest.chars().next().unwrap();

        if matches!(ch, '"' | '\'' | '`') {
            let end = scan_delimited_string_end(line, pos, ch);
            spans.push(SyntaxSpan {
                range: pos..end,
                kind: SyntaxTokenKind::JsonString,
            });
            pos = end;
            continue;
        }

        if ch.is_ascii_digit() {
            let mut end = pos + 1;
            if ch == '0'
                && matches!(line[end..].chars().next(), Some('x' | 'X'))
            {
                end += 1;
                while let Some(next) = line[end..].chars().next() {
                    if next.is_ascii_hexdigit() {
                        end += 1;
                    } else {
                        break;
                    }
                }
            } else {
                while let Some(next) = line[end..].chars().next() {
                    if next.is_ascii_digit() || matches!(next, '.' | 'e' | 'E' | '_') {
                        end += 1;
                    } else {
                        break;
                    }
                }
            }
            spans.push(SyntaxSpan {
                range: pos..end,
                kind: SyntaxTokenKind::JsonNumber,
            });
            pos = end;
            continue;
        }

        if is_js_ident_start(ch) {
            let mut end = pos + ch.len_utf8();
            while let Some(next) = line[end..].chars().next() {
                if is_js_ident_continue(next) {
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            let kind = classify_js_ident(&line[pos..end], &line[end..]);
            spans.push(SyntaxSpan {
                range: pos..end,
                kind,
            });
            pos = end;
            continue;
        }

        if matches!(
            ch,
            '{' | '}'
                | '['
                | ']'
                | '('
                | ')'
                | ';'
                | ','
                | '.'
                | ':'
                | '='
                | '!'
                | '+'
                | '-'
                | '*'
                | '/'
                | '<'
                | '>'
                | '&'
                | '|'
                | '?'
        ) {
            let end = pos + ch.len_utf8();
            spans.push(SyntaxSpan {
                range: pos..end,
                kind: SyntaxTokenKind::Punctuation,
            });
            pos = end;
            continue;
        }

        let start = pos;
        pos += ch.len_utf8();
        while pos < line.len() {
            let next_rest = &line[pos..];
            if next_rest.starts_with("//") || next_rest.starts_with("/*") {
                break;
            }
            let next = next_rest.chars().next().unwrap();
            if matches!(
                next,
                '"' | '\''
                    | '`'
                    | '{'
                    | '}'
                    | '['
                    | ']'
                    | '('
                    | ')'
                    | ';'
                    | ','
                    | '.'
                    | ':'
                    | '='
                    | '!'
                    | '+'
                    | '-'
                    | '*'
                    | '/'
                    | '<'
                    | '>'
                    | '&'
                    | '|'
                    | '?'
            ) || next.is_ascii_digit()
                || is_js_ident_start(next)
            {
                break;
            }
            pos += next.len_utf8();
        }
        spans.push(SyntaxSpan {
            range: start..pos,
            kind: SyntaxTokenKind::Plain,
        });
    }

    spans
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsCompletion {
    pub label: &'static str,
    pub insert_text: &'static str,
    pub cursor_back: usize,
    pub detail: &'static str,
}

const JS_COMPLETIONS: &[JsCompletion] = &[
    JsCompletion {
        label: "pm.globals.get",
        insert_text: "pm.globals.get('')",
        cursor_back: 2,
        detail: "Read global var",
    },
    JsCompletion {
        label: "pm.globals.set",
        insert_text: "pm.globals.set('', '')",
        cursor_back: 6,
        detail: "Write global var",
    },
    JsCompletion {
        label: "pm.globals.has",
        insert_text: "pm.globals.has('')",
        cursor_back: 2,
        detail: "Check global var",
    },
    JsCompletion {
        label: "pm.globals.unset",
        insert_text: "pm.globals.unset('')",
        cursor_back: 2,
        detail: "Delete global var",
    },
    JsCompletion {
        label: "pm.collectionVariables.get",
        insert_text: "pm.collectionVariables.get('')",
        cursor_back: 2,
        detail: "Read collection var",
    },
    JsCompletion {
        label: "pm.collectionVariables.set",
        insert_text: "pm.collectionVariables.set('', '')",
        cursor_back: 6,
        detail: "Write collection var",
    },
    JsCompletion {
        label: "pm.collectionVariables.has",
        insert_text: "pm.collectionVariables.has('')",
        cursor_back: 2,
        detail: "Check collection var",
    },
    JsCompletion {
        label: "pm.collectionVariables.unset",
        insert_text: "pm.collectionVariables.unset('')",
        cursor_back: 2,
        detail: "Delete collection var",
    },
    JsCompletion {
        label: "pm.request.url",
        insert_text: "pm.request.url",
        cursor_back: 0,
        detail: "Request URL",
    },
    JsCompletion {
        label: "pm.request.method",
        insert_text: "pm.request.method",
        cursor_back: 0,
        detail: "HTTP method",
    },
    JsCompletion {
        label: "pm.request.headers.get",
        insert_text: "pm.request.headers.get('')",
        cursor_back: 2,
        detail: "Get header",
    },
    JsCompletion {
        label: "pm.request.headers.has",
        insert_text: "pm.request.headers.has('')",
        cursor_back: 2,
        detail: "Check header",
    },
    JsCompletion {
        label: "pm.request.headers.add",
        insert_text: "pm.request.headers.add({ key: '', value: '' })",
        cursor_back: 14,
        detail: "Add header",
    },
    JsCompletion {
        label: "pm.request.headers.upsert",
        insert_text: "pm.request.headers.upsert({ key: '', value: '' })",
        cursor_back: 14,
        detail: "Set header",
    },
    JsCompletion {
        label: "pm.request.headers.remove",
        insert_text: "pm.request.headers.remove('')",
        cursor_back: 2,
        detail: "Remove header",
    },
    JsCompletion {
        label: "pm.request.headers.all",
        insert_text: "pm.request.headers.all()",
        cursor_back: 0,
        detail: "List headers",
    },
    JsCompletion {
        label: "pm.response.code",
        insert_text: "pm.response.code",
        cursor_back: 0,
        detail: "Status code",
    },
    JsCompletion {
        label: "pm.response.status",
        insert_text: "pm.response.status",
        cursor_back: 0,
        detail: "Status text",
    },
    JsCompletion {
        label: "pm.response.responseTime",
        insert_text: "pm.response.responseTime",
        cursor_back: 0,
        detail: "Duration (ms)",
    },
    JsCompletion {
        label: "pm.response.text()",
        insert_text: "pm.response.text()",
        cursor_back: 0,
        detail: "Body as text",
    },
    JsCompletion {
        label: "pm.response.json()",
        insert_text: "pm.response.json()",
        cursor_back: 0,
        detail: "Body as JSON",
    },
    JsCompletion {
        label: "pm.response.headers.get",
        insert_text: "pm.response.headers.get('')",
        cursor_back: 2,
        detail: "Get response header",
    },
    JsCompletion {
        label: "pm.response.headers.has",
        insert_text: "pm.response.headers.has('')",
        cursor_back: 2,
        detail: "Check response header",
    },
    JsCompletion {
        label: "pm.response.to.have.status",
        insert_text: "pm.response.to.have.status(200)",
        cursor_back: 4,
        detail: "Assert status",
    },
    JsCompletion {
        label: "pm.test",
        insert_text: "pm.test('', () => {\n  \n});",
        cursor_back: 16,
        detail: "Define test",
    },
    JsCompletion {
        label: "pm.expect",
        insert_text: "pm.expect()",
        cursor_back: 1,
        detail: "Assertion",
    },
    JsCompletion {
        label: "console.log",
        insert_text: "console.log()",
        cursor_back: 1,
        detail: "Log message",
    },
    JsCompletion {
        label: "console.info",
        insert_text: "console.info()",
        cursor_back: 1,
        detail: "Log info",
    },
    JsCompletion {
        label: "console.warn",
        insert_text: "console.warn()",
        cursor_back: 1,
        detail: "Log warning",
    },
    JsCompletion {
        label: "console.error",
        insert_text: "console.error()",
        cursor_back: 1,
        detail: "Log error",
    },
    JsCompletion {
        label: "JSON.parse",
        insert_text: "JSON.parse()",
        cursor_back: 1,
        detail: "Parse JSON",
    },
    JsCompletion {
        label: "JSON.stringify",
        insert_text: "JSON.stringify()",
        cursor_back: 1,
        detail: "Serialize JSON",
    },
    JsCompletion {
        label: "const",
        insert_text: "const ",
        cursor_back: 0,
        detail: "Constant",
    },
    JsCompletion {
        label: "let",
        insert_text: "let ",
        cursor_back: 0,
        detail: "Variable",
    },
    JsCompletion {
        label: "function",
        insert_text: "function () {\n  \n}",
        cursor_back: 9,
        detail: "Function",
    },
    JsCompletion {
        label: "if",
        insert_text: "if () {\n  \n}",
        cursor_back: 8,
        detail: "Conditional",
    },
    JsCompletion {
        label: "try",
        insert_text: "try {\n  \n} catch (err) {\n  \n}",
        cursor_back: 21,
        detail: "Try / catch",
    },
];

fn is_cursor_in_js_string_or_comment(line_before_cursor: &str) -> bool {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut chars = line_before_cursor.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            return true;
        }
        if matches!(ch, '"' | '\'' | '`') {
            quote = Some(ch);
        }
    }
    quote.is_some()
}

pub fn find_js_completions(
    text: &str,
    cursor: usize,
) -> Option<(Range<usize>, Vec<JsCompletion>)> {
    let clamped = cursor.min(text.len());
    let before = &text[..clamped];
    let line_start = before.rfind('\n').map(|idx| idx + 1).unwrap_or(0);
    let line_before = &before[line_start..];
    if is_cursor_in_js_string_or_comment(line_before) {
        return None;
    }
    let mut start = clamped;
    for (idx, ch) in before.char_indices().rev() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '$' | '.') {
            start = idx;
        } else {
            break;
        }
    }
    let prefix = &text[start..clamped];
    if prefix.is_empty() {
        return None;
    }
    let prefix_lower = prefix.to_lowercase();
    let mut exact_prefix = Vec::new();
    let mut contains = Vec::new();
    for &item in JS_COMPLETIONS {
        let label_lower = item.label.to_lowercase();
        if label_lower.starts_with(&prefix_lower) {
            exact_prefix.push(item);
        } else if label_lower.contains(&prefix_lower) {
            contains.push(item);
        }
    }
    exact_prefix.extend(contains);
    exact_prefix.truncate(7);
    if exact_prefix.is_empty() {
        return None;
    }
    if exact_prefix.len() == 1 && exact_prefix[0].insert_text == prefix {
        return None;
    }
    Some((start..clamped, exact_prefix))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonValueKind {
    String,
    Number,
    Bool,
    Null,
    Object,
    Array,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonFieldEntry {
    pub key_range: Range<usize>,
    pub key_name: String,
    pub value_range: Range<usize>,
    pub value_kind: JsonValueKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonBracketPair {
    pub open_offset: usize,
    pub close_offset: usize,
    pub open_line: usize,
    pub close_line: usize,
    pub is_object: bool,
    pub item_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonValueEntry {
    pub range: Range<usize>,
    pub kind: JsonValueKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JsonStructure {
    pub fields: Vec<JsonFieldEntry>,
    pub values: Vec<JsonValueEntry>,
    pub brackets: Vec<JsonBracketPair>,
}

impl JsonStructure {
    pub fn field_at_key(&self, offset: usize) -> Option<(usize, &JsonFieldEntry)> {
        self.fields
            .iter()
            .enumerate()
            .find(|(_, f)| offset >= f.key_range.start && offset < f.key_range.end)
    }

    pub fn value_at(&self, offset: usize) -> Option<&JsonValueEntry> {
        self.values
            .iter()
            .find(|v| offset >= v.range.start && offset < v.range.end)
    }

    pub fn bracket_at(&self, offset: usize) -> Option<(usize, &JsonBracketPair)> {
        self.brackets
            .iter()
            .enumerate()
            .find(|(_, b)| offset == b.open_offset || offset == b.close_offset)
    }

    pub fn enclosing_object_at(&self, offset: usize) -> Option<&JsonBracketPair> {
        self.brackets
            .iter()
            .filter(|b| b.is_object && b.open_offset <= offset && offset <= b.close_offset)
            .min_by_key(|b| b.close_offset - b.open_offset)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleFoldLine {
    pub line_idx: usize,
    pub start: usize,
    pub end: usize,
    pub fold_pair: Option<JsonBracketPair>,
    pub is_folded: bool,
    pub fold_summary: Option<String>,
}

struct JsonScanner<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: usize,
    out: JsonStructure,
}

impl<'a> JsonScanner<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            bytes: text.as_bytes(),
            pos: 0,
            line: 0,
            out: JsonStructure::default(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn advance(&mut self) -> Option<u8> {
        let b = self.bytes.get(self.pos).copied()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
        }
        Some(b)
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.advance();
            } else {
                break;
            }
        }
    }

    fn scan_string(&mut self) -> Option<Range<usize>> {
        if self.peek() != Some(b'"') {
            return None;
        }
        let start = self.pos;
        self.advance();
        let mut escaped = false;
        while let Some(b) = self.advance() {
            if escaped {
                escaped = false;
                continue;
            }
            if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                return Some(start..self.pos);
            }
        }
        Some(start..self.pos)
    }

    fn scan_number(&mut self) -> Range<usize> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.advance();
            } else {
                break;
            }
        }
        start..self.pos
    }

    fn scan_keyword(&mut self, word: &[u8]) -> Option<Range<usize>> {
        if self.bytes[self.pos..].starts_with(word) {
            let start = self.pos;
            self.pos += word.len();
            let next = self.peek();
            if next.is_none_or(|b| !(b.is_ascii_alphanumeric() || b == b'_')) {
                return Some(start..self.pos);
            }
            self.pos = start;
        }
        None
    }

    fn scan_value(&mut self) -> Option<(Range<usize>, JsonValueKind)> {
        self.skip_ws();
        let b = self.peek()?;
        match b {
            b'{' => Some(self.scan_object()),
            b'[' => Some(self.scan_array()),
            b'"' => {
                let range = self.scan_string()?;
                self.out.values.push(JsonValueEntry {
                    range: range.clone(),
                    kind: JsonValueKind::String,
                });
                Some((range, JsonValueKind::String))
            }
            b'-' | b'0'..=b'9' => {
                let range = self.scan_number();
                self.out.values.push(JsonValueEntry {
                    range: range.clone(),
                    kind: JsonValueKind::Number,
                });
                Some((range, JsonValueKind::Number))
            }
            b't' => {
                let range = self.scan_keyword(b"true")?;
                self.out.values.push(JsonValueEntry {
                    range: range.clone(),
                    kind: JsonValueKind::Bool,
                });
                Some((range, JsonValueKind::Bool))
            }
            b'f' => {
                let range = self.scan_keyword(b"false")?;
                self.out.values.push(JsonValueEntry {
                    range: range.clone(),
                    kind: JsonValueKind::Bool,
                });
                Some((range, JsonValueKind::Bool))
            }
            b'n' => {
                let range = self.scan_keyword(b"null")?;
                self.out.values.push(JsonValueEntry {
                    range: range.clone(),
                    kind: JsonValueKind::Null,
                });
                Some((range, JsonValueKind::Null))
            }
            _ => {
                self.advance();
                None
            }
        }
    }

    fn scan_object(&mut self) -> (Range<usize>, JsonValueKind) {
        let open_offset = self.pos;
        let open_line = self.line;
        self.advance();
        let mut item_count = 0usize;
        let mut closed = false;
        let mut close_offset = open_offset;
        let mut close_line = open_line;

        loop {
            self.skip_ws();
            let Some(b) = self.peek() else {
                break;
            };
            if b == b'}' {
                close_offset = self.pos;
                close_line = self.line;
                self.advance();
                closed = true;
                break;
            }
            if b == b',' {
                self.advance();
                continue;
            }
            if b == b'"' {
                let Some(key_range) = self.scan_string() else {
                    break;
                };
                self.skip_ws();
                if self.peek() == Some(b':') {
                    self.advance();
                    let raw_key = &self.text[key_range.clone()];
                    let key_name = serde_json::from_str::<String>(raw_key).unwrap_or_else(|_| {
                        raw_key
                            .strip_prefix('"')
                            .and_then(|s| s.strip_suffix('"'))
                            .unwrap_or(raw_key)
                            .to_string()
                    });
                    if let Some((value_range, value_kind)) = self.scan_value() {
                        item_count += 1;
                        self.out.fields.push(JsonFieldEntry {
                            key_range,
                            key_name,
                            value_range,
                            value_kind,
                        });
                    }
                } else {
                    self.out.values.push(JsonValueEntry {
                        range: key_range,
                        kind: JsonValueKind::String,
                    });
                }
            } else {
                let _ = self.scan_value();
            }
        }

        if closed {
            self.out.brackets.push(JsonBracketPair {
                open_offset,
                close_offset,
                open_line,
                close_line,
                is_object: true,
                item_count,
            });
            (open_offset..(close_offset + 1), JsonValueKind::Object)
        } else {
            (open_offset..self.pos, JsonValueKind::Object)
        }
    }

    fn scan_array(&mut self) -> (Range<usize>, JsonValueKind) {
        let open_offset = self.pos;
        let open_line = self.line;
        self.advance();
        let mut item_count = 0usize;
        let mut closed = false;
        let mut close_offset = open_offset;
        let mut close_line = open_line;

        loop {
            self.skip_ws();
            let Some(b) = self.peek() else {
                break;
            };
            if b == b']' {
                close_offset = self.pos;
                close_line = self.line;
                self.advance();
                closed = true;
                break;
            }
            if b == b',' {
                self.advance();
                continue;
            }
            if self.scan_value().is_some() {
                item_count += 1;
            }
        }

        if closed {
            self.out.brackets.push(JsonBracketPair {
                open_offset,
                close_offset,
                open_line,
                close_line,
                is_object: false,
                item_count,
            });
            (open_offset..(close_offset + 1), JsonValueKind::Array)
        } else {
            (open_offset..self.pos, JsonValueKind::Array)
        }
    }
}

pub fn analyze_json_structure(text: &str) -> JsonStructure {
    let mut scanner = JsonScanner::new(text);
    while scanner.pos < scanner.bytes.len() {
        scanner.skip_ws();
        if scanner.pos >= scanner.bytes.len() {
            break;
        }
        let _ = scanner.scan_value();
    }
    scanner.out
}

pub fn compute_visible_lines(
    text: &str,
    brackets: &[JsonBracketPair],
    folded_lines: &HashSet<usize>,
) -> Vec<VisibleFoldLine> {
    let mut ranges = Vec::new();
    let mut start = 0usize;
    for (idx, ch) in text.char_indices() {
        if ch == '\n' {
            ranges.push((start, idx));
            start = idx + 1;
        }
    }
    ranges.push((start, text.len()));

    let mut fold_by_line: HashMap<usize, &JsonBracketPair> = HashMap::new();
    for pair in brackets {
        if pair.close_line > pair.open_line {
            fold_by_line
                .entry(pair.open_line)
                .and_modify(|existing| {
                    if pair.close_line > existing.close_line {
                        *existing = pair;
                    }
                })
                .or_insert(pair);
        }
    }

    let mut visible = Vec::with_capacity(ranges.len());
    let mut line_idx = 0usize;
    while line_idx < ranges.len() {
        let (l_start, l_end) = ranges[line_idx];
        let pair = fold_by_line.get(&line_idx).copied();
        let is_folded = pair.is_some() && folded_lines.contains(&line_idx);
        let fold_summary = if let (true, Some(p)) = (is_folded, pair) {
            let close_char = if p.is_object { '}' } else { ']' };
            let after_close = ranges
                .get(p.close_line)
                .map(|(_, c_end)| &text[(p.close_offset + 1).min(*c_end)..*c_end])
                .unwrap_or("");
            let comma = if after_close.trim_start().starts_with(',') {
                ","
            } else {
                ""
            };
            let label = if p.item_count == 0 {
                format!("{close_char}{comma}")
            } else if p.is_object {
                let unit = if p.item_count == 1 { "key" } else { "keys" };
                format!(" … {} {unit} {close_char}{comma}", p.item_count)
            } else {
                let unit = if p.item_count == 1 { "item" } else { "items" };
                format!(" … {} {unit} {close_char}{comma}", p.item_count)
            };
            Some(label)
        } else {
            None
        };
        visible.push(VisibleFoldLine {
            line_idx,
            start: l_start,
            end: l_end,
            fold_pair: pair.cloned(),
            is_folded,
            fold_summary,
        });
        if is_folded
            && let Some(p) = pair
        {
            line_idx = p.close_line + 1;
        } else {
            line_idx += 1;
        }
    }

    visible
}

pub fn format_json_copy_value(text: &str, range: Range<usize>, kind: JsonValueKind) -> String {
    let start = range.start.min(text.len());
    let end = range.end.min(text.len()).max(start);
    let raw = &text[start..end];
    match kind {
        JsonValueKind::String => serde_json::from_str::<String>(raw).unwrap_or_else(|_| {
            raw.strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(raw)
                .to_string()
        }),
        JsonValueKind::Object | JsonValueKind::Array => serde_json::from_str::<serde_json::Value>(raw)
            .ok()
            .and_then(|v| serde_json::to_string_pretty(&v).ok())
            .unwrap_or_else(|| raw.to_string()),
        JsonValueKind::Number | JsonValueKind::Bool | JsonValueKind::Null => raw.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonCopyContext {
    pub copy_value: Option<String>,
    pub copy_object: Option<String>,
    pub copy_key: Option<String>,
    pub copy_selection: Option<String>,
}

pub fn build_json_copy_context(
    text: &str,
    structure: &JsonStructure,
    char_offset: Option<usize>,
    selected_range: Option<&Range<usize>>,
) -> Option<JsonCopyContext> {
    let copy_selection = selected_range
        .filter(|r| !r.is_empty())
        .map(|r| {
            let s = r.start.min(text.len());
            let e = r.end.min(text.len()).max(s);
            text[s..e].to_string()
        });

    let mut copy_value = None;
    let mut copy_object = None;
    let mut copy_key = None;

    if let Some(off) = char_offset {
        let enclosing = structure.enclosing_object_at(off).map(|pair| {
            format_json_copy_value(
                text,
                pair.open_offset..(pair.close_offset + 1),
                JsonValueKind::Object,
            )
        });

        if let Some((_, field)) = structure.field_at_key(off) {
            let val_text = format_json_copy_value(text, field.value_range.clone(), field.value_kind);
            copy_key = Some(field.key_name.clone());
            if field.value_kind == JsonValueKind::Object {
                copy_object = Some(val_text);
            } else {
                copy_value = Some(val_text);
                copy_object = enclosing;
            }
        } else if let Some((_, pair)) = structure.bracket_at(off)
            && pair.is_object
        {
            copy_object = Some(format_json_copy_value(
                text,
                pair.open_offset..(pair.close_offset + 1),
                JsonValueKind::Object,
            ));
        } else if let Some(val) = structure.value_at(off) {
            copy_value = Some(format_json_copy_value(text, val.range.clone(), val.kind));
            copy_object = enclosing;
        } else {
            copy_object = enclosing;
        }
    }

    if copy_value.is_none()
        && copy_object.is_none()
        && copy_key.is_none()
        && copy_selection.is_none()
    {
        return None;
    }
    Some(JsonCopyContext {
        copy_value,
        copy_object,
        copy_key,
        copy_selection,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RepairToken {
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Colon,
    Comma,
    Str(String),
    Number(String),
    Bool(bool),
    Null,
}

impl RepairToken {
    fn ends_value(&self) -> bool {
        matches!(
            self,
            Self::Str(_) | Self::Number(_) | Self::Bool(_) | Self::Null | Self::RBrace | Self::RBracket
        )
    }

    fn starts_value(&self) -> bool {
        matches!(
            self,
            Self::Str(_) | Self::Number(_) | Self::Bool(_) | Self::Null | Self::LBrace | Self::LBracket
        )
    }

    fn to_json_text(&self) -> String {
        match self {
            Self::LBrace => "{".to_string(),
            Self::RBrace => "}".to_string(),
            Self::LBracket => "[".to_string(),
            Self::RBracket => "]".to_string(),
            Self::Colon => ":".to_string(),
            Self::Comma => ",".to_string(),
            Self::Str(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()),
            Self::Number(n) => n.clone(),
            Self::Bool(true) => "true".to_string(),
            Self::Bool(false) => "false".to_string(),
            Self::Null => "null".to_string(),
        }
    }
}

fn lex_for_repair(input: &str) -> Vec<RepairToken> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch.is_whitespace() {
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            for next in chars.by_ref() {
                if next == '\n' {
                    break;
                }
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut prev = '\0';
            for next in chars.by_ref() {
                if prev == '*' && next == '/' {
                    break;
                }
                prev = next;
            }
            continue;
        }

        match ch {
            '{' => tokens.push(RepairToken::LBrace),
            '}' => tokens.push(RepairToken::RBrace),
            '[' => tokens.push(RepairToken::LBracket),
            ']' => tokens.push(RepairToken::RBracket),
            ':' => tokens.push(RepairToken::Colon),
            ',' => tokens.push(RepairToken::Comma),
            '"' | '\'' => {
                let quote = ch;
                let mut value = String::new();
                while let Some(inner) = chars.next() {
                    if inner == quote {
                        break;
                    }
                    if inner == '\\' {
                        if let Some(esc) = chars.next() {
                            match esc {
                                'n' => value.push('\n'),
                                'r' => value.push('\r'),
                                't' => value.push('\t'),
                                '\\' => value.push('\\'),
                                '"' => value.push('"'),
                                '\'' => value.push('\''),
                                other => value.push(other),
                            }
                        }
                    } else {
                        value.push(inner);
                    }
                }
                tokens.push(RepairToken::Str(value));
            }
            '-' | '0'..='9' => {
                let mut num = String::from(ch);
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_digit() || matches!(next, '.' | 'e' | 'E' | '+' | '-') {
                        num.push(next);
                        chars.next();
                    } else {
                        break;
                    }
                }
                tokens.push(RepairToken::Number(num));
            }
            other if other.is_alphanumeric() || other == '_' || other == '$' => {
                let mut ident = String::from(other);
                while let Some(&next) = chars.peek() {
                    if next.is_alphanumeric() || matches!(next, '_' | '$' | '-') {
                        ident.push(next);
                        chars.next();
                    } else {
                        break;
                    }
                }
                match ident.as_str() {
                    "true" | "True" | "TRUE" => tokens.push(RepairToken::Bool(true)),
                    "false" | "False" | "FALSE" => tokens.push(RepairToken::Bool(false)),
                    "null" | "None" | "NULL" | "undefined" => tokens.push(RepairToken::Null),
                    _ => tokens.push(RepairToken::Str(ident)),
                }
            }
            _ => {}
        }
    }

    tokens
}

pub fn repair_and_beautify_json(input: &str) -> Result<String, String> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(input) {
        return serde_json::to_string_pretty(&value)
            .map_err(|err| format!("Failed to beautify JSON: {err}"));
    }

    let raw_tokens = lex_for_repair(input);
    if raw_tokens.is_empty() {
        return Err("Could not repair JSON: input is empty".to_string());
    }

    let mut out: Vec<RepairToken> = Vec::with_capacity(raw_tokens.len() + 4);
    let mut stack: Vec<char> = Vec::new();

    for token in raw_tokens {
        match token {
            RepairToken::Comma => {
                if matches!(
                    out.last(),
                    None | Some(RepairToken::LBrace | RepairToken::LBracket | RepairToken::Comma | RepairToken::Colon)
                ) {
                    continue;
                }
                out.push(RepairToken::Comma);
            }
            RepairToken::RBrace | RepairToken::RBracket => {
                let expected_open = if token == RepairToken::RBrace { '{' } else { '[' };
                if !stack.contains(&expected_open) {
                    continue;
                }
                if out.last() == Some(&RepairToken::Colon) {
                    out.push(RepairToken::Null);
                }
                if out.last() == Some(&RepairToken::Comma) {
                    out.pop();
                }
                while let Some(open) = stack.pop() {
                    if open == expected_open {
                        out.push(token);
                        break;
                    }
                    out.push(if open == '{' {
                        RepairToken::RBrace
                    } else {
                        RepairToken::RBracket
                    });
                }
            }
            RepairToken::Colon => {
                if matches!(out.last(), None | Some(RepairToken::Colon | RepairToken::Comma)) {
                    continue;
                }
                out.push(RepairToken::Colon);
            }
            RepairToken::LBrace | RepairToken::LBracket => {
                if let Some(last) = out.last()
                    && last.ends_value()
                {
                    out.push(RepairToken::Comma);
                }
                stack.push(if token == RepairToken::LBrace { '{' } else { '[' });
                out.push(token);
            }
            value_token => {
                if let Some(last) = out.last()
                    && last.ends_value()
                    && value_token.starts_value()
                {
                    out.push(RepairToken::Comma);
                }
                out.push(value_token);
            }
        }
    }

    if out.last() == Some(&RepairToken::Colon) {
        out.push(RepairToken::Null);
    }
    if out.last() == Some(&RepairToken::Comma) {
        out.pop();
    }
    while let Some(open) = stack.pop() {
        out.push(if open == '{' {
            RepairToken::RBrace
        } else {
            RepairToken::RBracket
        });
    }

    let repaired: String = out.iter().map(RepairToken::to_json_text).collect();
    let value: serde_json::Value =
        serde_json::from_str(&repaired).map_err(|err| format!("Could not repair JSON: {err}"))?;
    serde_json::to_string_pretty(&value).map_err(|err| format!("Failed to beautify JSON: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_insert_closes_pairs_overtypes_and_wraps_selection() {
        assert_eq!(smart_insert("", 0..0, "{"), ("{}".to_string(), 1));
        assert_eq!(smart_insert("", 0..0, "("), ("()".to_string(), 1));
        assert_eq!(smart_insert("", 0..0, "["), ("[]".to_string(), 1));
        assert_eq!(smart_insert("", 0..0, "\""), ("\"\"".to_string(), 1));
        assert_eq!(smart_insert("{}", 1..1, "}"), ("{}".to_string(), 2));
        assert_eq!(smart_insert("\"\"", 1..1, "\""), ("\"\"".to_string(), 2));
        assert_eq!(smart_insert("hello", 0..5, "\""), ("\"hello\"".to_string(), 7));
        assert_eq!(smart_insert("abc", 1..2, "("), ("a(b)c".to_string(), 4));
    }

    #[test]
    fn smart_backspace_removes_empty_pair() {
        assert_eq!(smart_backspace_range("{}", 1), 0..2);
        assert_eq!(smart_backspace_range("[]", 1), 0..2);
        assert_eq!(smart_backspace_range("()", 1), 0..2);
        assert_eq!(smart_backspace_range("\"\"", 1), 0..2);
        assert_eq!(smart_backspace_range("{a}", 2), 1..2);
    }

    #[test]
    fn smart_newline_and_tab_manage_indentation() {
        let (expanded, cursor) = smart_newline("{}", 1..1);
        assert_eq!(expanded, "{\n  \n}");
        assert_eq!(cursor, 4);

        let (indented, cursor) = smart_newline("  {", 3..3);
        assert_eq!(indented, "  {\n    ");
        assert_eq!(cursor, 8);

        let (tabbed, cursor) = insert_tab("abc", 1..1);
        assert_eq!(tabbed, "a  bc");
        assert_eq!(cursor, 3);

        let (dedented, cursor) = remove_indent_on_line("    abc", 6);
        assert_eq!(dedented, "  abc");
        assert_eq!(cursor, 4);
    }

    #[test]
    fn line_copy_and_cut_ranges_cover_boundaries() {
        let text = "one\ntwo\nthree";
        assert_eq!(line_copy_text(text, 1), "one\n");
        assert_eq!(line_copy_text(text, 5), "two\n");
        assert_eq!(line_cut_range(text, 1), 0..4);
        assert_eq!(line_cut_range(text, 5), 4..8);
        assert_eq!(line_cut_range(text, 10), 7..13);
        assert_eq!(line_cut_range("solo", 2), 0..4);
    }

    #[test]
    fn move_lines_up_and_down_swaps_and_shifts_selection() {
        let text = "aa\nbbb\ncc";
        assert!(move_lines_up(text, 0..0).is_none());
        let (up, sel) = move_lines_up(text, 4..4).unwrap();
        assert_eq!(up, "bbb\naa\ncc");
        assert_eq!(sel, 1..1);

        let (down, sel) = move_lines_down(&up, 1..1).unwrap();
        assert_eq!(down, "aa\nbbb\ncc");
        assert_eq!(sel, 4..4);
        assert!(move_lines_down(text, 8..8).is_none());
    }

    #[test]
    fn find_all_matches_is_case_insensitive() {
        assert!(find_all_matches("hello", "").is_empty());
        let matches = find_all_matches("Foo bar FOO baz foo", "foo");
        assert_eq!(matches, vec![0..3, 8..11, 16..19]);
    }

    #[test]
    fn find_quoted_field_span_respects_escapes() {
        let text = r#"{"name": "alice \"dev\""}"#;
        assert_eq!(find_quoted_field_span(text, 2), Some(1..7));
        assert_eq!(find_quoted_field_span(text, 12), Some(9..24));
        assert_eq!(find_quoted_field_span(text, 0), None);
    }

    #[test]
    fn tokenize_json_line_classifies_tokens_and_covers_full_line() {
        let line = r#"  "name": "alice", "age": 30, "ok": true, "x": null"#;
        let spans = tokenize_json_line(line);

        let mut expected_pos = 0;
        for span in &spans {
            assert_eq!(span.range.start, expected_pos);
            assert!(span.range.end > span.range.start);
            expected_pos = span.range.end;
        }
        assert_eq!(expected_pos, line.len());

        let token_texts: Vec<(&str, SyntaxTokenKind)> = spans
            .iter()
            .map(|s| (&line[s.range.clone()], s.kind))
            .collect();
        assert!(token_texts.contains(&(r#""name""#, SyntaxTokenKind::JsonKey)));
        assert!(token_texts.contains(&(r#""alice""#, SyntaxTokenKind::JsonString)));
        assert!(token_texts.contains(&("30", SyntaxTokenKind::JsonNumber)));
        assert!(token_texts.contains(&("true", SyntaxTokenKind::JsonBool)));
        assert!(token_texts.contains(&("null", SyntaxTokenKind::JsonNull)));
    }

    #[test]
    fn repair_and_beautify_json_fixes_common_issues() {
        assert_eq!(
            repair_and_beautify_json(r#"{"a": 1 "b": 2}"#).unwrap(),
            "{\n  \"a\": 1,\n  \"b\": 2\n}"
        );
        assert_eq!(
            repair_and_beautify_json(r#"{"a": [1, 2,],}"#).unwrap(),
            "{\n  \"a\": [\n    1,\n    2\n  ]\n}"
        );
        assert_eq!(
            repair_and_beautify_json(r#"{"a": {"b": 1}"#).unwrap(),
            "{\n  \"a\": {\n    \"b\": 1\n  }\n}"
        );
        assert_eq!(
            repair_and_beautify_json(r#"{"a": 1}}}"#).unwrap(),
            "{\n  \"a\": 1\n}"
        );
        assert_eq!(
            repair_and_beautify_json("{ name: 'alice' age: 30 }").unwrap(),
            "{\n  \"name\": \"alice\",\n  \"age\": 30\n}"
        );
        assert!(repair_and_beautify_json("   ").is_err());
    }

    #[test]
    fn word_boundaries_navigate_url_segments() {
        let url = "https://{{API_URL}}/v1/users";
        assert_eq!(prev_word_boundary(url, url.len()), 23);
        assert_eq!(prev_word_boundary(url, 23), 22);
        assert_eq!(prev_word_boundary(url, 22), 20);
        assert_eq!(prev_word_boundary(url, 20), 17);
        assert_eq!(prev_word_boundary(url, 17), 10);
        assert_eq!(next_word_boundary(url, 0), 5);
        assert_eq!(next_word_boundary(url, 5), 10);
        assert_eq!(next_word_boundary(url, 10), 17);
        assert_eq!(next_word_boundary("foo   bar", 3), 9);
        assert_eq!(prev_word_boundary("foo   bar", 6), 0);
    }

    #[test]
    fn template_var_spans_and_trigger_handle_urls() {
        let line = "https://{{API_URL}}/{{}}/{{ user_id }}/{{bad{x}}}/tail";
        let spans = find_template_var_spans(line);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].name, "API_URL");
        assert_eq!(&line[spans[0].range.clone()], "{{API_URL}}");
        assert_eq!(spans[1].name, "user_id");
        assert_eq!(&line[spans[1].range.clone()], "{{ user_id }}");

        let t1 = find_template_trigger("{{", 2).unwrap();
        assert_eq!(t1.replace_range, 0..2);
        assert_eq!(t1.query, "");

        let t2 = find_template_trigger("https://{{API/foo", 13).unwrap();
        assert_eq!(t2.replace_range, 8..13);
        assert_eq!(t2.query, "API");

        let t3 = find_template_trigger("https://{{API}}/foo", 13).unwrap();
        assert_eq!(t3.replace_range, 8..15);
        assert_eq!(t3.query, "API");

        let t4 = find_template_trigger("{{API_URL}}/users", 6).unwrap();
        assert_eq!(t4.replace_range, 0..11);
        assert_eq!(t4.query, "API_");

        assert!(find_template_trigger("https://{{API}}/foo", 16).is_none());
        assert!(find_template_trigger("https://{{a/b", 13).is_none());
    }

    #[test]
    fn word_range_at_stops_at_url_punctuation() {
        let url = "https://api.example.com:8080/v1/users";
        assert_eq!(&url[word_range_at(url, 2)], "https");
        assert_eq!(&url[word_range_at(url, 5)], ":");
        assert_eq!(&url[word_range_at(url, 9)], "api");
        assert_eq!(&url[word_range_at(url, 11)], ".");
        assert_eq!(&url[word_range_at(url, 15)], "example");
        assert_eq!(&url[word_range_at(url, 25)], "8080");
        assert_eq!(&url[word_range_at(url, 34)], "users");

        let ident = "foo_bar baz";
        assert_eq!(&ident[word_range_at(ident, 4)], "foo_bar");
        assert_eq!(&ident[word_range_at(ident, 7)], " ");
        assert_eq!(&ident[word_range_at(ident, ident.len())], "baz");
        assert_eq!(word_range_at("", 0), 0..0);
    }

    #[test]
    fn tokenize_js_line_classifies_tokens_and_covers_full_line() {
        let line = r#"const x = pm.response.json(); // ok 42 true null"#;
        let spans = tokenize_js_line(line);

        let mut expected_pos = 0;
        for span in &spans {
            assert_eq!(span.range.start, expected_pos);
            assert!(span.range.end > span.range.start);
            expected_pos = span.range.end;
        }
        assert_eq!(expected_pos, line.len());

        let token_texts: Vec<(&str, SyntaxTokenKind)> = spans
            .iter()
            .map(|s| (&line[s.range.clone()], s.kind))
            .collect();
        assert!(token_texts.contains(&("const", SyntaxTokenKind::JsKeyword)));
        assert!(token_texts.contains(&("pm", SyntaxTokenKind::JsBuiltin)));
        assert!(token_texts.contains(&("json", SyntaxTokenKind::JsFunction)));
        assert!(token_texts.contains(&("// ok 42 true null", SyntaxTokenKind::JsComment)));

        let lit_line = "const ok = true; const n = 0xff; const s = 'hi'; /* note */";
        let lit_spans = tokenize_js_line(lit_line);
        let lit_tokens: Vec<(&str, SyntaxTokenKind)> = lit_spans
            .iter()
            .map(|s| (&lit_line[s.range.clone()], s.kind))
            .collect();
        assert!(lit_tokens.contains(&("true", SyntaxTokenKind::JsonBool)));
        assert!(lit_tokens.contains(&("0xff", SyntaxTokenKind::JsonNumber)));
        assert!(lit_tokens.contains(&("'hi'", SyntaxTokenKind::JsonString)));
        assert!(lit_tokens.contains(&("/* note */", SyntaxTokenKind::JsComment)));
    }

    #[test]
    fn find_js_completions_matches_pm_and_skips_strings_and_comments() {
        let (range, items) = find_js_completions("pm.res", 6).unwrap();
        assert_eq!(range, 0..6);
        assert!(items.iter().any(|c| c.label == "pm.response.json()"));
        assert!(items.iter().any(|c| c.label == "pm.response.code"));

        let (_, con_items) = find_js_completions("con", 3).unwrap();
        assert!(con_items.iter().any(|c| c.label == "console.log"));

        assert!(find_js_completions("const s = 'pm.res", 17).is_none());
        assert!(find_js_completions("// pm.res", 9).is_none());
        assert!(find_js_completions("pm.response.json()", 18).is_none());
    }

    #[test]
    fn analyze_json_structure_extracts_fields_values_brackets_and_folds() {
        let json = "{\n  \"name\": \"Alice\\nSmith\",\n  \"count\": 42,\n  \"user\": {\n    \"id\": 1\n  },\n  \"tags\": [\n    \"a\",\n    \"b\"\n  ]\n}";
        let structure = analyze_json_structure(json);

        let name_field = structure.fields.iter().find(|f| f.key_name == "name").unwrap();
        assert_eq!(name_field.value_kind, JsonValueKind::String);
        assert_eq!(
            format_json_copy_value(json, name_field.value_range.clone(), name_field.value_kind),
            "Alice\nSmith"
        );

        let count_field = structure.fields.iter().find(|f| f.key_name == "count").unwrap();
        assert_eq!(count_field.value_kind, JsonValueKind::Number);
        assert_eq!(
            format_json_copy_value(json, count_field.value_range.clone(), count_field.value_kind),
            "42"
        );

        let user_field = structure.fields.iter().find(|f| f.key_name == "user").unwrap();
        assert_eq!(user_field.value_kind, JsonValueKind::Object);
        let copied_obj =
            format_json_copy_value(json, user_field.value_range.clone(), user_field.value_kind);
        assert_eq!(copied_obj, "{\n  \"id\": 1\n}");

        let (b_idx, root_pair) = structure.bracket_at(0).unwrap();
        assert_eq!(structure.bracket_at(root_pair.close_offset).unwrap().0, b_idx);
        assert!(root_pair.is_object);
        assert_eq!(root_pair.item_count, 4);

        let mut folded = HashSet::new();
        folded.insert(3);
        let visible = compute_visible_lines(json, &structure.brackets, &folded);
        assert_eq!(visible.len(), 9);
        assert!(visible[3].is_folded);
        assert_eq!(visible[3].fold_summary.as_deref(), Some(" … 1 key },"));

        let mut folded_arr = HashSet::new();
        folded_arr.insert(6);
        let visible_arr = compute_visible_lines(json, &structure.brackets, &folded_arr);
        assert_eq!(visible_arr.len(), 8);
        assert_eq!(visible_arr[6].fold_summary.as_deref(), Some(" … 2 items ]"));
    }
}
