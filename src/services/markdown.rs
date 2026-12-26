#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineSpan {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownBlock {
    Heading {
        level: u8,
        spans: Vec<InlineSpan>,
    },
    Paragraph(Vec<InlineSpan>),
    BulletItem(Vec<InlineSpan>),
    NumberedItem {
        number: String,
        spans: Vec<InlineSpan>,
    },
    CodeBlock {
        lang: String,
        code: String,
    },
    Blockquote(Vec<InlineSpan>),
    Divider,
}

pub fn parse_inline(text: &str) -> Vec<InlineSpan> {
    let mut spans = Vec::new();
    let mut buf = String::new();
    let mut rest = text;

    let flush = |buf: &mut String, spans: &mut Vec<InlineSpan>| {
        if !buf.is_empty() {
            spans.push(InlineSpan::Text(std::mem::take(buf)));
        }
    };

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
        {
            flush(&mut buf, &mut spans);
            spans.push(InlineSpan::Code(after[..end].to_string()));
            rest = &after[end + 1..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
            && end > 0
        {
            flush(&mut buf, &mut spans);
            spans.push(InlineSpan::Bold(after[..end].to_string()));
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest.strip_prefix('*')
            && let Some(end) = after.find('*')
            && end > 0
        {
            flush(&mut buf, &mut spans);
            spans.push(InlineSpan::Italic(after[..end].to_string()));
            rest = &after[end + 1..];
            continue;
        }
        let ch = rest.chars().next().unwrap();
        buf.push(ch);
        rest = &rest[ch.len_utf8()..];
    }

    flush(&mut buf, &mut spans);
    spans
}

fn parse_numbered_item(line: &str) -> Option<(&str, &str)> {
    let dot_idx = line.find(". ")?;
    let prefix = &line[..dot_idx];
    if !prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit()) {
        Some((prefix, &line[dot_idx + 2..]))
    } else {
        None
    }
}

pub fn parse_markdown(input: &str) -> Vec<MarkdownBlock> {
    let mut blocks = Vec::new();
    let mut paragraph_lines: Vec<&str> = Vec::new();
    let mut in_code_block = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<&str> = Vec::new();

    let flush_paragraph = |lines: &mut Vec<&str>, blocks: &mut Vec<MarkdownBlock>| {
        if !lines.is_empty() {
            let joined = lines.join(" ");
            blocks.push(MarkdownBlock::Paragraph(parse_inline(&joined)));
            lines.clear();
        }
    };

    for raw_line in input.lines() {
        let trimmed = raw_line.trim();
        if in_code_block {
            if trimmed.starts_with("```") {
                blocks.push(MarkdownBlock::CodeBlock {
                    lang: std::mem::take(&mut code_lang),
                    code: code_lines.join("\n"),
                });
                code_lines.clear();
                in_code_block = false;
            } else {
                code_lines.push(raw_line);
            }
            continue;
        }

        if let Some(fence_rest) = trimmed.strip_prefix("```") {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            in_code_block = true;
            code_lang = fence_rest.trim().to_string();
            code_lines.clear();
            continue;
        }

        if trimmed.is_empty() {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            continue;
        }

        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            blocks.push(MarkdownBlock::Divider);
            continue;
        }

        if let Some(text) = trimmed.strip_prefix("### ") {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            blocks.push(MarkdownBlock::Heading {
                level: 3,
                spans: parse_inline(text),
            });
            continue;
        }
        if let Some(text) = trimmed.strip_prefix("## ") {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            blocks.push(MarkdownBlock::Heading {
                level: 2,
                spans: parse_inline(text),
            });
            continue;
        }
        if let Some(text) = trimmed.strip_prefix("# ") {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            blocks.push(MarkdownBlock::Heading {
                level: 1,
                spans: parse_inline(text),
            });
            continue;
        }

        if let Some(text) = trimmed.strip_prefix("> ") {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            blocks.push(MarkdownBlock::Blockquote(parse_inline(text)));
            continue;
        }

        if let Some(text) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            blocks.push(MarkdownBlock::BulletItem(parse_inline(text)));
            continue;
        }

        if let Some((num, text)) = parse_numbered_item(trimmed) {
            flush_paragraph(&mut paragraph_lines, &mut blocks);
            blocks.push(MarkdownBlock::NumberedItem {
                number: num.to_string(),
                spans: parse_inline(text),
            });
            continue;
        }

        paragraph_lines.push(trimmed);
    }

    if in_code_block {
        blocks.push(MarkdownBlock::CodeBlock {
            lang: code_lang,
            code: code_lines.join("\n"),
        });
    }
    flush_paragraph(&mut paragraph_lines, &mut blocks);
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_inline_bold_italic_and_code() {
        let spans = parse_inline("Hello **bold**, *italic*, and `code`!");
        assert_eq!(
            spans,
            vec![
                InlineSpan::Text("Hello ".to_string()),
                InlineSpan::Bold("bold".to_string()),
                InlineSpan::Text(", ".to_string()),
                InlineSpan::Italic("italic".to_string()),
                InlineSpan::Text(", and ".to_string()),
                InlineSpan::Code("code".to_string()),
                InlineSpan::Text("!".to_string()),
            ]
        );
    }

    #[test]
    fn parses_markdown_blocks() {
        let md = "# Title\n\nLine one\nline two\n\n- item a\n1. step one\n> quote\n---\n```json\n{\"a\":1}\n```";
        let blocks = parse_markdown(md);
        assert!(matches!(blocks[0], MarkdownBlock::Heading { level: 1, .. }));
        assert!(matches!(blocks[1], MarkdownBlock::Paragraph(_)));
        assert!(matches!(blocks[2], MarkdownBlock::BulletItem(_)));
        assert!(matches!(blocks[3], MarkdownBlock::NumberedItem { .. }));
        assert!(matches!(blocks[4], MarkdownBlock::Blockquote(_)));
        assert_eq!(blocks[5], MarkdownBlock::Divider);
        assert_eq!(
            blocks[6],
            MarkdownBlock::CodeBlock {
                lang: "json".to_string(),
                code: "{\"a\":1}".to_string(),
            }
        );
    }
}
