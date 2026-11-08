//! Doxygen comments to Markdown docs, by `docs/doc-comments.md`'s
//! conventions: `\param`s become the parameter table, `\returns` the
//! "Returns" sentence, `\threadsafety` and `\since` labelled lines, `\sa`
//! the closing "See also" links and `\code` a `c` fence.

use std::fmt::Write;

/// Generated sections wrap at this many columns.
const WIDTH: usize = 76;

/// What a doc is converted with.
pub struct Context<'a> {
    /// The declaration's parameters: C name, Lilac name.
    pub params: &'a [(String, String)],
    /// The C name, when the Lilac one differs.
    pub c_name: Option<&'a str>,
    /// The Lilac name of a C name a link names, if it has one.
    pub link: &'a dyn Fn(&str) -> Option<String>,
}

/// The Markdown lines of the doc in the raw comment `raw` (`None` for no
/// comment). A declaration with no comment but a new name still gets a
/// line saying its C name.
pub fn convert(raw: Option<&str>, context: &Context) -> Vec<String> {
    let parsed = raw
        .map(|raw| Parsed::read(&strip(raw), context))
        .unwrap_or_default();
    parsed.render(context)
}

/// The lines of a comment without its markers, dedented. Text on a
/// line that opens the comment is trimmed and does not count towards
/// the indentation of the lines below it.
pub fn strip(raw: &str) -> Vec<String> {
    let mut lines: Vec<(bool, String)> = Vec::new();
    let mut in_block = false;
    for line in raw.lines() {
        let mut text = line.trim_start();
        let mut block_line = in_block;
        let mut opens = false;
        for opener in ["/**<", "/*!<", "/**", "/*!", "/*"] {
            if let Some(rest) = text.strip_prefix(opener) {
                text = rest;
                in_block = true;
                block_line = false;
                opens = true;
                break;
            }
        }
        if !in_block {
            for opener in ["///<", "//!<", "///", "//!", "//"] {
                if let Some(rest) = text.strip_prefix(opener) {
                    text = rest;
                    break;
                }
            }
        }
        if in_block {
            if let Some(rest) = text.trim_end().strip_suffix("*/") {
                text = rest;
                in_block = false;
            }
            if block_line {
                if let Some(rest) = text.strip_prefix('*') {
                    text = rest;
                }
            }
        }
        if opens {
            text = text.trim_start();
        }
        lines.push((opens, text.trim_end().replace('\t', "    ")));
    }
    let indent = lines
        .iter()
        .filter(|(opens, line)| !opens && !line.trim().is_empty())
        .map(|(_, line)| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    let mut lines: Vec<String> = lines
        .into_iter()
        .map(|(opens, line)| {
            if line.trim().is_empty() {
                String::new()
            } else if opens {
                line
            } else {
                line[indent..].to_owned()
            }
        })
        .collect();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let blank = lines.iter().take_while(|line| line.is_empty()).count();
    lines.drain(..blank);
    lines
}

/// Where a line that continues a command goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Body,
    Param(usize),
    Returns,
    Thread,
    Since,
    See,
}

/// A comment read into the sections it is rendered in.
#[derive(Default)]
struct Parsed {
    body: Vec<String>,
    params: Vec<(String, String)>,
    returns: String,
    thread: String,
    since: String,
    see: Vec<String>,
}

impl Parsed {
    fn read(lines: &[String], context: &Context) -> Self {
        let mut parsed = Self::default();
        let mut into = Section::Body;
        let mut in_code = false;
        for line in lines {
            let trimmed = line.trim();
            if in_code {
                if command(trimmed).is_some_and(|(name, _)| name == "endcode") {
                    parsed.body.push("```".to_owned());
                    in_code = false;
                } else {
                    parsed.body.push(line.clone());
                }
                continue;
            }
            if trimmed.is_empty() {
                parsed.body.push(String::new());
                into = Section::Body;
                continue;
            }
            match command(trimmed) {
                Some((name, rest)) if parsed.block_command(name, rest, &mut into, context) => {
                    if name == "code" {
                        in_code = true;
                    }
                }
                _ => parsed.continue_with(into, line, trimmed, context),
            }
        }
        if in_code {
            parsed.body.push("```".to_owned());
        }
        parsed
    }

    /// Handles a line starting with the command `name`; false when it is
    /// not one that starts a section.
    fn block_command(
        &mut self,
        name: &str,
        rest: &str,
        into: &mut Section,
        context: &Context,
    ) -> bool {
        match name {
            "param" => {
                let (param, text) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let lilac = context
                    .params
                    .iter()
                    .find(|(c, _)| c == param)
                    .map_or(param, |(_, lilac)| lilac.as_str());
                self.params
                    .push((lilac.to_owned(), inline(text.trim(), context)));
                *into = Section::Param(self.params.len() - 1);
            }
            "returns" | "return" | "result" | "retval" => {
                append(&mut self.returns, &inline(rest, context));
                *into = Section::Returns;
            }
            "threadsafety" => {
                append(&mut self.thread, &inline(rest, context));
                *into = Section::Thread;
            }
            "since" => {
                append(&mut self.since, rest);
                *into = Section::Since;
            }
            "sa" | "see" => {
                self.see_also(rest, context);
                *into = Section::See;
            }
            "note" | "warning" | "deprecated" | "attention" | "remark" | "remarks" => {
                let label = match name {
                    "warning" => "Warning",
                    "deprecated" => "Deprecated",
                    "attention" => "Attention",
                    "note" => "Note",
                    _ => "Remark",
                };
                self.body.push(
                    format!("{label}: {}", inline(rest, context))
                        .trim_end()
                        .to_owned(),
                );
                *into = Section::Body;
            }
            "brief" | "details" | "short" => {
                self.body.push(inline(rest, context));
                *into = Section::Body;
            }
            "code" => self.body.push("```c".to_owned()),
            "file" | "defgroup" | "ingroup" | "addtogroup" | "name" | "internal" | "{" | "}"
            | "hideinitializer" => {}
            _ => return false,
        }
        true
    }

    fn continue_with(&mut self, into: Section, line: &str, trimmed: &str, context: &Context) {
        match into {
            Section::Body => self.body.push(inline(line, context)),
            Section::Param(index) => append(&mut self.params[index].1, &inline(trimmed, context)),
            Section::Returns => append(&mut self.returns, &inline(trimmed, context)),
            Section::Thread => append(&mut self.thread, &inline(trimmed, context)),
            Section::Since => append(&mut self.since, trimmed),
            Section::See => self.see_also(trimmed, context),
        }
    }

    fn see_also(&mut self, names: &str, context: &Context) {
        for name in names.split(|ch: char| ch.is_whitespace() || ch == ',') {
            let name = name
                .trim_end_matches(['.', ';', ':'])
                .trim_end_matches("()");
            if name.is_empty() {
                continue;
            }
            let link = link_text(name, context);
            if !self.see.contains(&link) {
                self.see.push(link);
            }
        }
    }

    fn render(&self, context: &Context) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for line in &self.body {
            if line.is_empty() && out.last().is_none_or(String::is_empty) {
                continue;
            }
            out.push(line.clone());
        }
        while out.last().is_some_and(String::is_empty) {
            out.pop();
        }
        if let Some(c_name) = context.c_name {
            paragraph(&mut out, vec![format!("Named `{c_name}` in C.")]);
        }
        if !self.params.is_empty() {
            let mut table = vec![
                "| Parameter | Meaning |".to_owned(),
                "| --- | --- |".to_owned(),
            ];
            for (name, text) in &self.params {
                table.push(format!("| `{name}` | {} |", text.replace('|', "\\|")));
            }
            paragraph(&mut out, table);
        }
        if !self.returns.is_empty() {
            paragraph(
                &mut out,
                wrap(&format!("Returns {}", lower_first(&self.returns))),
            );
        }
        if !self.thread.is_empty() {
            paragraph(&mut out, wrap(&format!("Thread safety: {}", self.thread)));
        }
        if !self.since.is_empty() {
            let since = self
                .since
                .split_once("available since ")
                .map_or(self.since.as_str(), |(_, version)| version);
            paragraph(&mut out, wrap(&format!("Since: {since}")));
        }
        if !self.see.is_empty() {
            let joined = match self.see.split_last() {
                Some((last, [])) => last.clone(),
                Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
                None => String::new(),
            };
            paragraph(&mut out, wrap(&format!("See also {joined}.")));
        }
        out
    }
}

/// The command a line starts with (`\param` or `@param`), its name without
/// any `[in]` and the rest of the line.
fn command(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix('\\').or_else(|| line.strip_prefix('@'))?;
    let end = rest
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '{' || ch == '}'))
        .unwrap_or(rest.len());
    let (name, mut after) = rest.split_at(end);
    if name.is_empty() {
        return None;
    }
    if after.starts_with('[') {
        after = after.find(']').map_or("", |close| &after[close + 1..]);
    }
    if let Some(stripped) = after.strip_prefix("{.") {
        after = stripped
            .find('}')
            .map_or("", |close| &stripped[close + 1..]);
    }
    Some((name, after.trim()))
}

/// Applies the inline commands: `\c x` and `\p x` to code, `\b x` to bold,
/// `\a x`, `\e x` and `\em x` to italics, `\ref X` to a link.
fn inline(text: &str, context: &Context) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['\\', '@']) {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let name_end = after
            .find(|ch: char| !ch.is_ascii_alphabetic())
            .unwrap_or(after.len());
        let name = &after[..name_end];
        let word_text = after[name_end..].strip_prefix(' ');
        let starts_word =
            at == 0 || rest[..at].ends_with(|ch: char| ch.is_whitespace() || ch == '(');
        match (name, word_text) {
            ("c" | "p" | "b" | "a" | "e" | "em" | "ref", Some(word_text)) if starts_word => {
                let word_end = word_text
                    .find(char::is_whitespace)
                    .unwrap_or(word_text.len());
                let word = &word_text[..word_end];
                let trimmed = word.trim_end_matches(['.', ',', ';', ':', ')', '!', '?']);
                let tail = &word[trimmed.len()..];
                match name {
                    "c" | "p" => {
                        let _ = write!(out, "`{trimmed}`");
                    }
                    "b" => {
                        let _ = write!(out, "**{trimmed}**");
                    }
                    "ref" => out.push_str(&link_text(trimmed.trim_end_matches("()"), context)),
                    _ => {
                        let _ = write!(out, "*{trimmed}*");
                    }
                }
                out.push_str(tail);
                rest = &word_text[word_end..];
            }
            ("n", _) if starts_word && at + 1 + name_end == rest.len() => {
                rest = "";
            }
            _ => {
                out.push(rest.as_bytes()[at] as char);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A link to the declaration the C name `name` binds (`[SDL_Init]`), or
/// the name as code when nothing binds it.
fn link_text(name: &str, context: &Context) -> String {
    match (context.link)(name) {
        Some(lilac) => format!("[{lilac}]"),
        None => format!("`{name}`"),
    }
}

/// `text` with its first letter lowered when it starts a word, not a name
/// (`The` but not `NULL` or `SDL_Init`).
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second))
            if first.is_ascii_uppercase() && second.is_ascii_lowercase() =>
        {
            let mut lowered = String::with_capacity(text.len());
            lowered.push(first.to_ascii_lowercase());
            lowered.push_str(&text[1..]);
            lowered
        }
        _ => text.to_owned(),
    }
}

fn append(text: &mut String, more: &str) {
    let more = more.trim();
    if more.is_empty() {
        return;
    }
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(more);
}

/// Adds `lines` after a blank line.
fn paragraph(out: &mut Vec<String>, lines: Vec<String>) {
    if !out.is_empty() {
        out.push(String::new());
    }
    out.extend(lines);
}

/// `text` wrapped at [`WIDTH`] columns, breaking only at spaces.
fn wrap(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + word.len() > WIDTH {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The doc comment of the `#define` on line `line` (0-based) of `source`:
/// a `/** … */` or `///` block ending on the line before it, else a
/// trailing `/**< … */` or `///<` on its own line.
pub fn macro_comment<S: AsRef<str>>(source: &[S], line: usize) -> Option<String> {
    let text = source.get(line)?.as_ref();
    if let Some(at) = text
        .find("/**<")
        .or_else(|| text.find("///<"))
        .or_else(|| text.find("/*!<"))
    {
        let mut comment = text[at..].to_owned();
        if comment.starts_with("/*") && !comment.contains("*/") {
            for next in source.iter().skip(line + 1) {
                let next = next.as_ref();
                comment.push('\n');
                comment.push_str(next);
                if next.contains("*/") {
                    break;
                }
            }
        }
        return Some(comment);
    }
    let previous = line
        .checked_sub(1)
        .map(|index| source[index].as_ref().trim())?;
    if previous.ends_with("*/") {
        let mut start = line - 1;
        while !source[start].as_ref().contains("/*") {
            start = start.checked_sub(1)?;
        }
        let opener = source[start].as_ref().trim_start();
        if !(opener.starts_with("/**") || opener.starts_with("/*!")) || opener.starts_with("/**<") {
            return None;
        }
        return Some(join_lines(&source[start..line]));
    }
    let doc_line = |text: &str| {
        let text = text.trim_start();
        text.starts_with("///") && !text.starts_with("///<") && !text.starts_with("////")
    };
    if doc_line(source[line - 1].as_ref()) {
        let mut start = line - 1;
        while start > 0 && doc_line(source[start - 1].as_ref()) {
            start -= 1;
        }
        return Some(join_lines(&source[start..line]));
    }
    None
}

fn join_lines<S: AsRef<str>>(lines: &[S]) -> String {
    lines
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<&str>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{convert, macro_comment, Context};

    fn sdl_link(name: &str) -> Option<String> {
        name.starts_with("SDL_").then(|| name.to_owned())
    }

    #[test]
    fn unbound_names_are_code() {
        let context = Context {
            params: &[],
            c_name: None,
            link: &sdl_link,
        };
        let raw = "/** Like \\ref memcpy.\n\\sa SDL_memcpy\n\\sa memmove */";
        assert_eq!(
            convert(Some(raw), &context).join("\n"),
            "Like `memcpy`.\n\nSee also [SDL_memcpy] and `memmove`."
        );
    }

    #[test]
    fn sdl_sections_become_markdown() {
        let raw = "/**
 * Create a window.
 *
 * The size is a request.
 *
 * \\param title the title of the window, in UTF-8 encoding.
 * \\param w the width | in pixels.
 * \\returns the window that was created or NULL on failure; call
 *          SDL_GetError() for more information.
 *
 * \\threadsafety This function should only be called on the main thread.
 *
 * \\since This function is available since SDL 3.2.0.
 *
 * \\sa SDL_CreatePopupWindow
 * \\sa SDL_DestroyWindow
 */";
        let params = [
            ("title".to_owned(), "title".to_owned()),
            ("w".to_owned(), "w".to_owned()),
        ];
        let context = Context {
            params: &params,
            c_name: None,
            link: &sdl_link,
        };
        let lines = convert(Some(raw), &context);
        assert_eq!(
            lines.join("\n"),
            "Create a window.

The size is a request.

| Parameter | Meaning |
| --- | --- |
| `title` | the title of the window, in UTF-8 encoding. |
| `w` | the width \\| in pixels. |

Returns the window that was created or NULL on failure; call SDL_GetError()
for more information.

Thread safety: This function should only be called on the main thread.

Since: SDL 3.2.0.

See also [SDL_CreatePopupWindow] and [SDL_DestroyWindow]."
        );
    }

    #[test]
    fn inline_commands_and_code() {
        let raw = "/// Uses \\c count and \\p size, \\b not \\e this.\n/// \\code\n/// int x = 1;\n/// \\endcode\n/// \\returns The count.";
        let context = Context {
            params: &[],
            c_name: Some("type"),
            link: &sdl_link,
        };
        assert_eq!(
            convert(Some(raw), &context).join("\n"),
            "Uses `count` and `size`, **not** *this*.\n```c\nint x = 1;\n```\n\nNamed `type` in C.\n\nReturns the count."
        );
    }

    #[test]
    fn trailing_comments_strip() {
        let context = Context {
            params: &[],
            c_name: None,
            link: &sdl_link,
        };
        assert_eq!(
            convert(Some("/**< the x coordinate */"), &context),
            ["the x coordinate"]
        );
        assert_eq!(convert(Some("///< the y"), &context), ["the y"]);
    }

    #[test]
    fn macro_comments_are_found() {
        let source = [
            "/**",
            " * A flag.",
            " */",
            "#define A 1",
            "#define B 2 /**< b's doc */",
            "/// c's doc",
            "#define C 3",
            "int x; /* not a doc */",
            "#define D 4",
        ];
        assert_eq!(
            macro_comment(&source, 3).as_deref(),
            Some("/**\n * A flag.\n */")
        );
        assert_eq!(
            macro_comment(&source, 4).as_deref(),
            Some("/**< b's doc */")
        );
        assert_eq!(macro_comment(&source, 6).as_deref(), Some("/// c's doc"));
        assert_eq!(macro_comment(&source, 8), None);
    }
}
