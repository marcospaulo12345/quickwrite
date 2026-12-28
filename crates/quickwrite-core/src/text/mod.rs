//! Deterministic text pre/post-processing: size limits, byte-exact masking of fenced code blocks
//! and URLs, placeholder integrity checks, and inline code span verification (D-013).
//!
//! Implemented in pure Rust without `regex` to avoid ReDoS risk and keep the daemon lightweight.

use std::collections::BTreeMap;

use thiserror::Error;

const DEFAULT_PLACEHOLDER_PREFIX: &str = "QW";

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum TextError {
    #[error("input text is empty or contains only whitespace")]
    EmptyInput,
    #[error("input exceeds character limit ({actual} > {max_chars} chars)")]
    ExceedsMaxChars { actual: usize, max_chars: usize },
    #[error("model returned an empty response")]
    EmptyOutput,
    #[error(
        "model corrupted protected placeholder '{placeholder}' (expected {expected}, found {found})"
    )]
    CorruptedPlaceholder {
        placeholder: String,
        expected: usize,
        found: usize,
    },
    #[error("model emitted unexpected or malformed placeholder marker")]
    MalformedPlaceholderMarker,
    #[error(
        "model altered or dropped inline code span {snippet} (expected >= {expected}, found {found})"
    )]
    CorruptedInlineCode {
        snippet: String,
        expected: usize,
        found: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskedPayload {
    pub original_text: String,
    pub masked_text: String,
    pub placeholder_prefix: String,
    pub code_blocks: Vec<String>,
    pub urls: Vec<String>,
    pub inline_code_counts: BTreeMap<String, usize>,
    pub input_chars: usize,
    pub leading_ws: String,
    pub trailing_ws: String,
}

impl MaskedPayload {
    pub fn block_placeholder(&self, idx: usize) -> String {
        format!("[[{}_BLOCK_{idx}]]", self.placeholder_prefix)
    }

    pub fn url_placeholder(&self, idx: usize) -> String {
        format!("[[{}_URL_{idx}]]", self.placeholder_prefix)
    }

    /// Returns `true` when there is natural text outside masked code blocks and URLs.
    ///
    /// If `false` (e.g., user selected only a URL or only a fenced code block), the pipeline
    /// can safely short-circuit and return the original text without calling the AI API.
    pub fn has_prose_to_transform(&self) -> bool {
        let mut remainder = self.masked_text.clone();
        for idx in 0..self.code_blocks.len() {
            remainder = remainder.replace(&self.block_placeholder(idx), "");
        }
        for idx in 0..self.urls.len() {
            remainder = remainder.replace(&self.url_placeholder(idx), "");
        }
        !remainder.trim().is_empty()
    }
}

/// Validates input length and deterministically masks fenced code blocks and URLs.
///
/// Inline code spans (`...`) remain visible to the model for better grammatical agreement and
/// are recorded for strict byte-exact post-response verification.
pub fn prepare_input(input: &str, max_chars: usize) -> Result<MaskedPayload, TextError> {
    if input.trim().is_empty() {
        return Err(TextError::EmptyInput);
    }

    let input_chars = input.chars().count();
    if input_chars > max_chars {
        return Err(TextError::ExceedsMaxChars {
            actual: input_chars,
            max_chars,
        });
    }

    let (leading_ws, core, trailing_ws) = split_outer_whitespace(input);
    let placeholder_prefix = choose_non_colliding_prefix(core);

    let (after_blocks, code_blocks) = mask_fenced_code_blocks(core, &placeholder_prefix);
    let (masked_text, urls) = mask_urls_outside_inline_code(&after_blocks, &placeholder_prefix);
    let inline_code_counts = collect_inline_code_counts(&masked_text);

    Ok(MaskedPayload {
        original_text: input.to_owned(),
        masked_text,
        placeholder_prefix,
        code_blocks,
        urls,
        inline_code_counts,
        input_chars,
        leading_ws: leading_ws.to_owned(),
        trailing_ws: trailing_ws.to_owned(),
    })
}

/// Validates model output against all protected placeholders and inline code spans, then restores
/// fenced code blocks and URLs byte-for-byte.
pub fn validate_and_restore(
    payload: &MaskedPayload,
    raw_model_output: &str,
) -> Result<String, TextError> {
    let stripped = strip_echoed_text_wrapper(raw_model_output.trim(), payload.masked_text.trim());
    let cleaned_owned = normalize_model_spaces(stripped, &payload.masked_text);
    let cleaned = cleaned_owned.as_str();
    if cleaned.is_empty() {
        return Err(TextError::EmptyOutput);
    }

    // 1. Every placeholder must appear exactly once.
    for idx in 0..payload.code_blocks.len() {
        let ph = payload.block_placeholder(idx);
        let found = cleaned.matches(&ph).count();
        if found != 1 {
            return Err(TextError::CorruptedPlaceholder {
                placeholder: ph,
                expected: 1,
                found,
            });
        }
    }
    for idx in 0..payload.urls.len() {
        let ph = payload.url_placeholder(idx);
        let found = cleaned.matches(&ph).count();
        if found != 1 {
            return Err(TextError::CorruptedPlaceholder {
                placeholder: ph,
                expected: 1,
                found,
            });
        }
    }

    // 2. Verify inline code spans before unmasking (fenced blocks are still placeholders).
    let output_inline_counts = collect_inline_code_counts(cleaned);
    for (snippet, &expected) in &payload.inline_code_counts {
        let found = output_inline_counts.get(snippet).copied().unwrap_or(0);
        if found < expected {
            return Err(TextError::CorruptedInlineCode {
                snippet: snippet.clone(),
                expected,
                found,
            });
        }
    }

    // 3. Restore fenced code blocks and URLs byte-for-byte.
    // Because `placeholder_prefix` is guaranteed absent from the original input, none of the
    // restored blocks or URLs can contain `[[{prefix}_`.
    let mut restored = cleaned.to_owned();
    for (idx, block) in payload.code_blocks.iter().enumerate() {
        let ph = payload.block_placeholder(idx);
        restored = restored.replacen(&ph, block, 1);
    }
    for (idx, url) in payload.urls.iter().enumerate() {
        let ph = payload.url_placeholder(idx);
        restored = restored.replacen(&ph, url, 1);
    }

    // 4. Reject if the model hallucinated any extra or partially mutated placeholder token.
    let marker_probe = format!("[[{}_", payload.placeholder_prefix);
    if restored.contains(&marker_probe) {
        return Err(TextError::MalformedPlaceholderMarker);
    }

    let mut final_output = String::with_capacity(
        payload.leading_ws.len() + restored.len() + payload.trailing_ws.len(),
    );
    final_output.push_str(&payload.leading_ws);
    final_output.push_str(&restored);
    final_output.push_str(&payload.trailing_ws);

    Ok(final_output)
}

fn split_outer_whitespace(input: &str) -> (&str, &str, &str) {
    let trimmed_start = input.trim_start();
    let leading_len = input.len() - trimmed_start.len();
    let core = trimmed_start.trim_end();
    let trailing_start = leading_len + core.len();
    (&input[..leading_len], core, &input[trailing_start..])
}

fn choose_non_colliding_prefix(text: &str) -> String {
    let mut candidate = DEFAULT_PLACEHOLDER_PREFIX.to_owned();
    let mut suffix = 1usize;
    while text.contains(&format!("[[{candidate}_")) {
        candidate = format!("{DEFAULT_PLACEHOLDER_PREFIX}{suffix}");
        suffix += 1;
    }
    candidate
}

/// Strips a single outer `<text>...</text>` wrapper ONLY if the model echoed our prompt delimiter
/// and the original input did not already start/end with it.
fn strip_echoed_text_wrapper<'a>(output: &'a str, original_core: &str) -> &'a str {
    if original_core.starts_with("<text>") && original_core.ends_with("</text>") {
        return output;
    }
    if let Some(inner) = output
        .strip_prefix("<text>")
        .and_then(|s| s.strip_suffix("</text>"))
    {
        return inner.trim();
    }
    output
}

/// Normalizes non-breaking spaces (`U+00A0`, `U+202F`) injected by some LLM families (observed
/// in `openai/gpt-oss-120b` during Phase 3 benchmark) back to regular ASCII spaces, strictly when
/// the original masked prose did not contain them. Restored code blocks and URLs are untouched.
fn normalize_model_spaces(output: &str, original_masked: &str) -> String {
    let mut normalized = output.to_owned();
    if !original_masked.contains('\u{00a0}') && normalized.contains('\u{00a0}') {
        normalized = normalized.replace('\u{00a0}', " ");
    }
    if !original_masked.contains('\u{202f}') && normalized.contains('\u{202f}') {
        normalized = normalized.replace('\u{202f}', " ");
    }
    normalized
}

#[derive(Debug, Clone, Copy)]
struct LineSpan {
    start: usize,
    end: usize,     // includes trailing newline if present
    content: usize, // end excluding trailing \r\n or \n
}

fn scan_lines(text: &str) -> Vec<LineSpan> {
    let mut lines = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0usize;
    while start < bytes.len() {
        let mut i = start;
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
        let end = if i < bytes.len() { i + 1 } else { i };
        let content = if i > start && bytes[i - 1] == b'\r' {
            i - 1
        } else {
            i
        };
        lines.push(LineSpan {
            start,
            end,
            content,
        });
        start = end;
    }
    lines
}

fn parse_opening_fence(line: &str) -> Option<(u8, usize)> {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let bytes = trimmed.as_bytes();
    let first = *bytes.first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let fence_len = bytes.iter().take_while(|&&b| b == first).count();
    if fence_len < 3 {
        return None;
    }
    let info = &trimmed[fence_len..];
    // CommonMark: backtick fence info strings cannot contain backticks (prevents misparsing
    // single-line multi-backtick inline code like ```foo``` as an opening fence).
    if first == b'`' && info.as_bytes().contains(&b'`') {
        return None;
    }
    Some((first, fence_len))
}

fn is_closing_fence(line: &str, fence_char: u8, min_len: usize) -> bool {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let bytes = trimmed.as_bytes();
    let run = bytes.iter().take_while(|&&b| b == fence_char).count();
    if run < min_len {
        return false;
    }
    trimmed[run..].bytes().all(|b| b == b' ' || b == b'\t')
}

/// Masks properly closed fenced code blocks (```...``` or ~~~...~~~) byte-for-byte.
/// Unclosed opening fences are left as literal prose so we never swallow the rest of a prompt.
fn mask_fenced_code_blocks(text: &str, prefix: &str) -> (String, Vec<String>) {
    let lines = scan_lines(text);
    let mut out = String::with_capacity(text.len());
    let mut blocks = Vec::new();
    let mut idx = 0usize;

    while idx < lines.len() {
        let line_str = &text[lines[idx].start..lines[idx].content];
        if let Some((fence_char, fence_len)) = parse_opening_fence(line_str) {
            let mut close_idx = None;
            for (cand_idx, cand_line) in lines.iter().enumerate().skip(idx + 1) {
                let cand_str = &text[cand_line.start..cand_line.content];
                if is_closing_fence(cand_str, fence_char, fence_len) {
                    close_idx = Some(cand_idx);
                    break;
                }
            }

            if let Some(end_line_idx) = close_idx {
                let block_start = lines[idx].start;
                let block_end = lines[end_line_idx].content;
                let trailing_newline = &text[block_end..lines[end_line_idx].end];

                let block_idx = blocks.len();
                blocks.push(text[block_start..block_end].to_owned());
                out.push_str(&format!("[[{prefix}_BLOCK_{block_idx}]]"));
                out.push_str(trailing_newline);
                idx = end_line_idx + 1;
                continue;
            }
        }

        out.push_str(&text[lines[idx].start..lines[idx].end]);
        idx += 1;
    }

    (out, blocks)
}

/// Finds CommonMark inline code spans (`...`, ``...``, etc.) as byte ranges `[start, end)`.
/// Spans never cross blank lines (`\n\n` or `\r\n\r\n`) to avoid pairing an unclosed backtick
/// with another paragraph.
fn find_inline_code_ranges(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let open_start = i;
        while i < bytes.len() && bytes[i] == b'`' {
            i += 1;
        }
        let tick_len = i - open_start;

        // Scan forward for an exact matching run of `tick_len` backticks.
        let mut j = i;
        let mut found_end = None;
        while j < bytes.len() {
            if bytes[j] == b'`' {
                let run_start = j;
                while j < bytes.len() && bytes[j] == b'`' {
                    j += 1;
                }
                if j - run_start == tick_len {
                    let inner = &text[i..run_start];
                    if !inner.contains("\n\n") && !inner.contains("\r\n\r\n") {
                        found_end = Some(j);
                    }
                    break;
                }
            } else {
                j += 1;
            }
        }

        if let Some(end) = found_end {
            ranges.push((open_start, end));
            i = end;
        }
        // If no matching closing run was found, leave opening backticks as literal text and
        // continue from `i` (right after the opening run).
    }

    ranges
}

fn collect_inline_code_counts(text: &str) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for (start, end) in find_inline_code_ranges(text) {
        *counts.entry(text[start..end].to_owned()).or_insert(0) += 1;
    }
    counts
}

fn mask_urls_outside_inline_code(text: &str, prefix: &str) -> (String, Vec<String>) {
    let inline_ranges = find_inline_code_ranges(text);
    let mut out = String::with_capacity(text.len());
    let mut urls = Vec::new();
    let mut cursor = 0usize;

    for (span_start, span_end) in inline_ranges {
        mask_urls_in_segment(&text[cursor..span_start], prefix, &mut out, &mut urls);
        out.push_str(&text[span_start..span_end]);
        cursor = span_end;
    }
    mask_urls_in_segment(&text[cursor..], prefix, &mut out, &mut urls);

    (out, urls)
}

fn starts_with_http_scheme(segment: &str) -> Option<usize> {
    if segment.len() >= 8 && segment.as_bytes()[..8].eq_ignore_ascii_case(b"https://") {
        Some(8)
    } else if segment.len() >= 7 && segment.as_bytes()[..7].eq_ignore_ascii_case(b"http://") {
        Some(7)
    } else {
        None
    }
}

fn is_valid_url_boundary_before(prev: Option<char>) -> bool {
    match prev {
        None => true,
        Some(ch) => !ch.is_ascii_alphanumeric(),
    }
}

fn is_url_body_char(ch: char) -> bool {
    !ch.is_whitespace()
        && !matches!(
            ch,
            '<' | '>' | '"' | '\'' | '`' | '{' | '}' | '|' | '\\' | '^'
        )
}

fn trim_trailing_url_punctuation(candidate: &str) -> &str {
    let mut slice = candidate;
    while let Some(last) = slice.chars().last() {
        let should_trim = match last {
            '.' | ',' | ';' | ':' | '!' | '?' => true,
            ')' => {
                let opens = slice.bytes().filter(|&b| b == b'(').count();
                let closes = slice.bytes().filter(|&b| b == b')').count();
                closes > opens
            }
            ']' => {
                let opens = slice.bytes().filter(|&b| b == b'[').count();
                let closes = slice.bytes().filter(|&b| b == b']').count();
                closes > opens
            }
            _ => false,
        };
        if should_trim {
            slice = &slice[..slice.len() - last.len_utf8()];
        } else {
            break;
        }
    }
    slice
}

fn mask_urls_in_segment(segment: &str, prefix: &str, out: &mut String, urls: &mut Vec<String>) {
    let mut i = 0usize;
    let mut prev_char: Option<char> = None;

    while i < segment.len() {
        if is_valid_url_boundary_before(prev_char)
            && let Some(scheme_len) = starts_with_http_scheme(&segment[i..])
        {
            let body_start = i + scheme_len;
            let mut end = body_start;
            for (rel_idx, ch) in segment[body_start..].char_indices() {
                if !is_url_body_char(ch) {
                    end = body_start + rel_idx;
                    break;
                }
                end = body_start + rel_idx + ch.len_utf8();
            }

            let trimmed = trim_trailing_url_punctuation(&segment[i..end]);
            let has_host = trimmed.len() > scheme_len
                && !trimmed[scheme_len..].starts_with('/')
                && !trimmed[scheme_len..].starts_with('?');

            if has_host {
                let url_idx = urls.len();
                urls.push(trimmed.to_owned());
                out.push_str(&format!("[[{prefix}_URL_{url_idx}]]"));
                prev_char = trimmed.chars().last();
                i += trimmed.len();
                continue;
            }
        }

        let ch = segment[i..].chars().next().expect("valid UTF-8 boundary");
        out.push(ch);
        prev_char = Some(ch);
        i += ch.len_utf8();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_and_restores_fenced_blocks_and_urls_byte_for_byte() {
        let input = concat!(
            "Olha o erro em https://docs.rs/reqwest/latest/reqwest/.\n\n",
            "```rust\n",
            "// url interna https://ignored.example.com/path e `inline`\n",
            "fn main() {\n",
            "    println!(\"olá\");\n",
            "}\n",
            "```\n\n",
            "Veja também [Wiki](https://en.wikipedia.org/wiki/Rust_(programming_language)) e `cargo test --workspace`."
        );

        let payload = prepare_input(input, 8_000).unwrap();
        assert_eq!(payload.code_blocks.len(), 1);
        assert_eq!(payload.urls.len(), 2);
        assert_eq!(payload.urls[0], "https://docs.rs/reqwest/latest/reqwest/");
        assert_eq!(
            payload.urls[1],
            "https://en.wikipedia.org/wiki/Rust_(programming_language)"
        );
        assert!(payload.masked_text.contains("[[QW_BLOCK_0]]"));
        assert!(payload.masked_text.contains("[[QW_URL_0]]."));
        assert!(payload.masked_text.contains("[Wiki]([[QW_URL_1]])"));
        assert!(payload.masked_text.contains("`cargo test --workspace`"));
        assert_eq!(
            payload.inline_code_counts.get("`cargo test --workspace`"),
            Some(&1)
        );
        assert!(payload.has_prose_to_transform());

        let simulated_model_output = payload
            .masked_text
            .replace("Olha o erro em", "Look at the error in")
            .replace("Veja também", "See also")
            .replace(" e ", " and ");

        let restored = validate_and_restore(&payload, &simulated_model_output).unwrap();
        assert!(restored.contains("https://docs.rs/reqwest/latest/reqwest/."));
        assert!(restored.contains("// url interna https://ignored.example.com/path e `inline`"));
        assert!(
            restored.contains("[Wiki](https://en.wikipedia.org/wiki/Rust_(programming_language))")
        );
        assert!(restored.contains("`cargo test --workspace`"));
    }

    #[test]
    fn avoids_placeholder_collision_with_user_input() {
        let input = "Não quebre [[QW_BLOCK_0]] ao mascarar:\n```sh\necho hi\n```\nE acesse https://example.com.";
        let payload = prepare_input(input, 8_000).unwrap();
        assert_eq!(payload.placeholder_prefix, "QW1");
        assert!(payload.masked_text.contains("[[QW_BLOCK_0]]"));
        assert!(payload.masked_text.contains("[[QW1_BLOCK_0]]"));
        assert!(payload.masked_text.contains("[[QW1_URL_0]]"));

        let restored = validate_and_restore(&payload, &payload.masked_text).unwrap();
        assert_eq!(restored, input);
    }

    #[test]
    fn preserves_urls_inside_inline_code_without_double_masking() {
        let input = "Rode `curl https://api.groq.com/openai/v1/models` e consulte https://console.groq.com/docs/models.";
        let payload = prepare_input(input, 8_000).unwrap();

        assert_eq!(payload.urls, vec!["https://console.groq.com/docs/models"]);
        assert!(
            payload
                .masked_text
                .contains("`curl https://api.groq.com/openai/v1/models`")
        );
        assert!(payload.masked_text.contains("[[QW_URL_0]]."));

        // Corrupting the URL inside inline code must be caught by inline code verification.
        let bad_output = payload
            .masked_text
            .replace("api.groq.com", "api.evil.example");
        assert!(matches!(
            validate_and_restore(&payload, &bad_output),
            Err(TextError::CorruptedInlineCode { .. })
        ));
    }

    #[test]
    fn rejects_missing_duplicated_or_mutated_placeholders() {
        let input = "Veja https://example.com e:\n```\nlet x = 1;\n```";
        let payload = prepare_input(input, 8_000).unwrap();

        let missing = payload.masked_text.replace("[[QW_BLOCK_0]]", "");
        assert!(matches!(
            validate_and_restore(&payload, &missing),
            Err(TextError::CorruptedPlaceholder {
                expected: 1,
                found: 0,
                ..
            })
        ));

        let duplicated = format!("{} [[QW_URL_0]]", payload.masked_text);
        assert!(matches!(
            validate_and_restore(&payload, &duplicated),
            Err(TextError::CorruptedPlaceholder {
                expected: 1,
                found: 2,
                ..
            })
        ));

        let hallucinated = format!("{} [[QW_BLOCK_99]]", payload.masked_text);
        assert!(matches!(
            validate_and_restore(&payload, &hallucinated),
            Err(TextError::MalformedPlaceholderMarker)
        ));
    }

    #[test]
    fn validates_inline_code_spans_including_multi_backticks() {
        let input = "Use ``code with ` tick`` e `config.toml` duas vezes: `config.toml`.";
        let payload = prepare_input(input, 8_000).unwrap();
        assert_eq!(
            payload.inline_code_counts.get("``code with ` tick``"),
            Some(&1)
        );
        assert_eq!(payload.inline_code_counts.get("`config.toml`"), Some(&2));

        // Adding a new inline code span (e.g. ImprovePrompt formatting) is allowed.
        let enhanced =
            "Use ``code with ` tick`` and `config.toml` twice: `config.toml` via `quickwrite`.";
        assert!(validate_and_restore(&payload, enhanced).is_ok());

        // Dropping one duplicate occurrence must fail.
        let dropped_one = "Use ``code with ` tick`` and `config.toml` once.";
        assert!(matches!(
            validate_and_restore(&payload, dropped_one),
            Err(TextError::CorruptedInlineCode {
                expected: 2,
                found: 1,
                ..
            })
        ));
    }

    #[test]
    fn treats_unclosed_fence_as_literal_prose() {
        let input = "Aqui faltou fechar:\n```rust\nlet a = 1;\nTexto normal depois.";
        let payload = prepare_input(input, 8_000).unwrap();
        assert!(payload.code_blocks.is_empty());
        assert_eq!(payload.masked_text, input);
    }

    #[test]
    fn handles_unicode_char_limits_empty_input_and_prose_short_circuit() {
        assert!(matches!(
            prepare_input("   \n\t  ", 100),
            Err(TextError::EmptyInput)
        ));

        // 5 accented Portuguese chars (10 bytes UTF-8) must pass a 5-char limit.
        let five_chars = "áéíóú";
        assert_eq!(five_chars.len(), 10);
        assert!(prepare_input(five_chars, 5).is_ok());
        assert!(matches!(
            prepare_input("áéíóú!", 5),
            Err(TextError::ExceedsMaxChars {
                actual: 6,
                max_chars: 5
            })
        ));

        let url_only = "  https://example.com/docs  ";
        let payload = prepare_input(url_only, 100).unwrap();
        assert!(!payload.has_prose_to_transform());
        assert_eq!(
            validate_and_restore(&payload, &payload.masked_text).unwrap(),
            url_only
        );
    }

    #[test]
    fn preserves_outer_whitespace_and_strips_echoed_text_wrapper() {
        let input = "  olá mundo\n";
        let payload = prepare_input(input, 100).unwrap();
        let restored = validate_and_restore(&payload, "<text>\nhello world\n</text>").unwrap();
        assert_eq!(restored, "  hello world\n");
    }

    #[test]
    fn preserves_crlf_fenced_blocks_and_tilde_fences() {
        let input = "Teste:\r\n~~~json\r\n{\"a\": 1}\r\n~~~\r\nFim.";
        let payload = prepare_input(input, 500).unwrap();
        assert_eq!(payload.code_blocks, vec!["~~~json\r\n{\"a\": 1}\r\n~~~"]);
        let restored = validate_and_restore(&payload, &payload.masked_text).unwrap();
        assert_eq!(restored, input);
    }

    #[test]
    fn normalizes_model_injected_nbsp_without_touching_code_blocks() {
        let input = "Recebi HTTP 401 no GNOME 50:\n```txt\nkeep\u{00a0}nbsp\n```";
        let payload = prepare_input(input, 500).unwrap();
        let model_out = "Got HTTP\u{202f}401 on GNOME\u{00a0}50:\n[[QW_BLOCK_0]]";
        let restored = validate_and_restore(&payload, model_out).unwrap();
        assert_eq!(
            restored,
            "Got HTTP 401 on GNOME 50:\n```txt\nkeep\u{00a0}nbsp\n```"
        );
    }
}
