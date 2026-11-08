//! Doc comments as the editor shows them. A `///` comment is Markdown
//! (`Def::doc`); before a hover, completion item or signature help shows
//! it, a fence with no language becomes a `lilac` one, so it is
//! highlighted, and a link to a declaration (`[List.add]`,
//! ``[`List.add`]``) gets the declaration's place as its target. A link
//! that names nothing is left as written and faded (`hints.rs`).
//! Markdown's own links (`[text](url)`, `[text][label]`) are left alone.

use lilac_resolve::{DefId, Resolved, Segment};
use lilac_span::{BytePos, Doc, Span};

use crate::index::Retained;

/// One link to a declaration in a doc's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocLink {
    /// Its line in the doc's text, from 0.
    pub line: usize,
    /// Its byte range in that line, the brackets included.
    pub start: usize,
    /// The end of the range.
    pub end: usize,
    /// The path it names, without backticks (`List.add`).
    pub path: String,
}

/// Every link to a declaration in `text`: `[path]` or ``[`path`]``, where
/// a path is identifiers joined by `.`, outside fenced and indented code
/// and code spans, not right after a name or a `]` (`List[T]` is a type),
/// and not followed by `(`, `[` or `:` (Markdown's own links and label
/// definitions).
#[must_use]
pub fn links(text: &str) -> Vec<DocLink> {
    let mut found = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    for (line_index, line) in text.split('\n').enumerate() {
        if let Some(marker) = fence_marker(line) {
            match fence {
                Some((byte, count)) if marker.0 == byte && marker.1 >= count => fence = None,
                Some(_) => {}
                None => fence = Some((marker.0, marker.1)),
            }
            continue;
        }
        if fence.is_some() || is_indented_code(line) {
            continue;
        }
        scan_line(line, line_index, &mut found);
    }
    found
}

/// The links of one line outside code fences.
fn scan_line(line: &str, line_index: usize, found: &mut Vec<DocLink>) {
    let bytes = line.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'`' => at = skip_code_span(bytes, at),
            b'[' => {
                let after_name = at > 0 && (is_name_byte(bytes[at - 1]) || bytes[at - 1] == b']');
                match (!after_name).then(|| link_at(line, at)).flatten() {
                    Some((end, path)) => {
                        found.push(DocLink {
                            line: line_index,
                            start: at,
                            end,
                            path,
                        });
                        at = end;
                    }
                    None => at += 1,
                }
            }
            _ => at += 1,
        }
    }
}

/// The link starting at the `[` at `at`: its end and path.
fn link_at(line: &str, at: usize) -> Option<(usize, String)> {
    let rest = &line[at + 1..];
    let close = rest.find(']')?;
    let inner = &rest[..close];
    let path = inner
        .strip_prefix('`')
        .and_then(|inner| inner.strip_suffix('`'))
        .unwrap_or(inner);
    if !is_path(path) {
        return None;
    }
    let end = at + 1 + close + 1;
    if matches!(line.as_bytes().get(end), Some(b'(' | b'[' | b':')) {
        return None;
    }
    Some((end, path.to_owned()))
}

/// Identifiers joined by single `.`s.
fn is_path(path: &str) -> bool {
    !path.is_empty()
        && path.split('.').all(|segment| {
            let mut bytes = segment.bytes();
            bytes
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
                && bytes.all(is_name_byte)
        })
}

fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Past the code span starting at the backtick run at `at`, or past the
/// run when nothing on the line closes it.
fn skip_code_span(bytes: &[u8], at: usize) -> usize {
    let run = bytes[at..].iter().take_while(|&&byte| byte == b'`').count();
    let mut search = at + run;
    while search < bytes.len() {
        if bytes[search] == b'`' {
            let close = bytes[search..]
                .iter()
                .take_while(|&&byte| byte == b'`')
                .count();
            if close == run {
                return search + close;
            }
            search += close;
        } else {
            search += 1;
        }
    }
    at + run
}

/// A fence line's marker byte and run length (```` ``` ```` or `~~~`,
/// at most three spaces in).
fn fence_marker(line: &str) -> Option<(u8, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let byte = *trimmed.as_bytes().first()?;
    if byte != b'`' && byte != b'~' {
        return None;
    }
    let run = trimmed.bytes().take_while(|&b| b == byte).count();
    (run >= 3).then_some((byte, run))
}

/// An indented code line: four spaces or a tab in.
fn is_indented_code(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with('\t')
}

/// `text` with its code highlighted as Lilac: a fence that opens with no
/// language opens as `lilac`, and an indented code block (four spaces in,
/// after a blank line, not inside a list) becomes a `lilac` fence.
#[must_use]
pub fn with_default_fences(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut fence: Option<(u8, usize)> = None;
    // Whether the last line with text was a list item or inside one.
    let mut in_list = false;
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if let Some(marker) = fence_marker(line) {
            match fence {
                Some((byte, count)) if marker.0 == byte && marker.1 >= count => fence = None,
                Some(_) => {}
                None => {
                    fence = Some(marker);
                    if line.trim_start_matches([' ', '`', '~']).trim().is_empty() {
                        out.push(format!("{line}lilac"));
                        index += 1;
                        continue;
                    }
                }
            }
            out.push(line.to_owned());
            index += 1;
            continue;
        }
        let after_blank = index == 0 || lines[index - 1].trim().is_empty();
        if fence.is_none() && is_indented_code(line) && after_blank && !in_list {
            let mut block_end = index;
            let mut last_code = index;
            while block_end < lines.len()
                && (is_indented_code(lines[block_end]) || lines[block_end].trim().is_empty())
            {
                if !lines[block_end].trim().is_empty() {
                    last_code = block_end;
                }
                block_end += 1;
            }
            out.push("```lilac".to_owned());
            for code in &lines[index..=last_code] {
                let code = code
                    .strip_prefix("    ")
                    .or_else(|| code.strip_prefix('\t'))
                    .unwrap_or("");
                out.push(code.to_owned());
            }
            out.push("```".to_owned());
            index = last_code + 1;
            continue;
        }
        if fence.is_none() && !line.trim().is_empty() {
            in_list = is_list_item(line) || (in_list && line.starts_with(' '));
        }
        out.push(line.to_owned());
        index += 1;
    }
    out.join("\n")
}

/// A Markdown list item: `-`, `*` or `+`, or a number and `.` or `)`,
/// then a space, at most three spaces in.
fn is_list_item(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &trimmed[digits..];
    let marker = if digits == 0 {
        rest.strip_prefix(['-', '*', '+'])
    } else {
        rest.strip_prefix(['.', ')'])
    };
    marker.is_some_and(|rest| rest.starts_with(' '))
}

/// `def`'s doc as the editor shows it: fences defaulted to `lilac`, and
/// each link to a declaration in a document the server knows aimed at it
/// (a file URI with a `#L` line, which editors open at that line).
#[must_use]
pub fn markdown(retained: &Retained, resolved: &Resolved, def: DefId) -> Option<String> {
    let text = &resolved.def(def).doc.as_ref()?.text;
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    // Back to front, so earlier ranges on a line stay put.
    for link in links(text).iter().rev() {
        let Some(Segment::Def(target)) = resolved.doc_link(def, &link.path) else {
            continue;
        };
        let Some(url) = target_url(retained, resolved, target) else {
            continue;
        };
        lines[link.line].insert_str(link.end, &format!("({url})"));
    }
    Some(with_default_fences(&lines.join("\n")))
}

/// A file URI to `target`'s name, with its line.
fn target_url(retained: &Retained, resolved: &Resolved, target: DefId) -> Option<String> {
    let span = resolved.def(target).name_span;
    if span.is_dummy() {
        return None;
    }
    let uri = retained.file_uris.get(&span.file)?;
    let (line, column) = retained.session.source_map.line_col(span)?;
    Some(format!("{uri}#L{line},{column}"))
}

/// Where `link` sits in the source of `doc`: each doc line is a source
/// line after its `///` and at most one space.
#[must_use]
pub fn link_span(source: &str, doc: &Doc, link: &DocLink) -> Option<Span> {
    let lo = doc.span.lo.0 as usize;
    let hi = (doc.span.hi.0 as usize).min(source.len());
    let mut offset = lo;
    for (index, line) in source.get(lo..hi)?.split('\n').enumerate() {
        if index == link.line {
            let marker = line.find("///")?;
            let mut start = marker + 3;
            if line.as_bytes().get(start) == Some(&b' ') {
                start += 1;
            }
            let base = offset + start;
            let to = |at: usize| u32::try_from(base + at).ok().map(BytePos);
            return Some(Span {
                lo: to(link.start)?,
                hi: to(link.end)?,
                file: doc.span.file,
            });
        }
        offset += line.len() + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(text: &str) -> Vec<String> {
        links(text).into_iter().map(|link| link.path).collect()
    }

    #[test]
    fn finds_plain_and_code_links() {
        assert_eq!(
            paths("See [List.add] and [`Io.print`], or [add]."),
            ["List.add", "Io.print", "add"]
        );
    }

    #[test]
    fn leaves_markdown_links_and_types_alone() {
        assert!(paths("[text](https://example.com) [label][1] [x]: y").is_empty());
        assert!(paths("a `List[T]` and Memory[T] and [T][U]").is_empty());
        assert!(paths("[not a path] [a..b] [1x] \\[escaped]").is_empty());
    }

    #[test]
    fn skips_code() {
        let text = "```\n[List.add]\n```\n    [Indented]\n`[In.span]` [Out]";
        assert_eq!(paths(text), ["Out"]);
        let link = &links(text)[0];
        assert_eq!((link.line, link.start, link.end), (4, 12, 17));
    }

    #[test]
    fn indented_code_becomes_a_lilac_fence() {
        assert_eq!(
            with_default_fences("Like:\n\n    a = 1\n\n    b = 2\n\nafter\n    not code"),
            "Like:\n\n```lilac\na = 1\n\nb = 2\n```\n\nafter\n    not code"
        );
        assert_eq!(
            with_default_fences("- item\n\n    more of the item"),
            "- item\n\n    more of the item"
        );
    }

    #[test]
    fn fences_default_to_lilac() {
        assert_eq!(
            with_default_fences("a\n```\nx\n```\n~~~c\ny\n~~~\n  ````\n```\n````"),
            "a\n```lilac\nx\n```\n~~~c\ny\n~~~\n  ````lilac\n```\n````"
        );
    }
}
