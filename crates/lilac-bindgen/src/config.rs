//! `bindings.toml`: the headers to bind, for which targets, and where the
//! bindings go. It is read with `lilac-manifest`'s TOML reader, so its
//! syntax errors are `E075` like a `lilac.toml`'s, and a setting this
//! module does not know or a wrong value is `E081`.

use std::path::{Path, PathBuf};

use lilac_error::{closest, codes, Diagnostic, Diags};
use lilac_manifest::toml::{self, Entry, Table, ValueKind};
use lilac_span::{FileId, SourceMap, Span};
use lilac_target::{Os, Target};

/// The configuration's file name.
pub const CONFIG_FILE: &str = "bindings.toml";

/// The sections a `bindings.toml` takes.
const SECTIONS: &[&str] = &["bindings", "output", "constants", "rename"];

/// The settings of `[bindings]`.
const BINDINGS_KEYS: &[&str] = &[
    "headers",
    "include",
    "prefixes",
    "targets",
    "clang-args",
    "flags",
    "skip",
];

/// The settings of `[output]`.
const OUTPUT_KEYS: &[&str] = &["dir", "namespace", "tests"];

/// A read `bindings.toml`, every path made absolute against its folder.
#[derive(Clone, Debug)]
pub struct Config {
    /// The folder holding the file.
    pub dir: PathBuf,
    /// The headers to include, as `#include <…>` names them.
    pub headers: Vec<String>,
    /// The folders headers are searched in (`-I`). Declarations from
    /// headers outside them are not bound.
    pub include: Vec<PathBuf>,
    /// The name prefixes to bind (`SDL_`); none binds every name.
    pub prefixes: Vec<String>,
    /// The targets the headers are read for, in order.
    pub targets: Vec<Target>,
    /// More arguments for libclang (`-DNAME`).
    pub clang_args: Vec<String>,
    /// Typedefs that are flags besides the names ending in `Flags`.
    pub flags: Vec<String>,
    /// Names (or `prefix*`, or a header's file name) to leave out.
    pub skip: Vec<String>,
    /// The folder the bindings and `SKIPPED.md` are written to.
    pub output: PathBuf,
    /// The namespace the bindings are mounted as (`SDL.C`).
    pub namespace: Option<String>,
    /// The folder the layout tests are written to, if any.
    pub tests: Option<PathBuf>,
    /// A constant's type by name or name prefix: a typedef of the headers
    /// or a Lilac type.
    pub constants: Vec<(String, String)>,
    /// Lilac names for C names.
    pub rename: Vec<(String, String)>,
}

/// Why a configuration could not be read.
#[derive(Debug)]
pub enum ConfigError {
    /// The file could not be read.
    Io(String),
    /// The file has mistakes, reported in `diags` against `source_map`.
    Invalid {
        /// The configuration's text.
        source_map: SourceMap,
        /// Its `E075`s and `E081`s.
        diags: Diags,
    },
}

impl Config {
    /// Reads the configuration at `path`.
    pub fn read(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|error| {
            ConfigError::Io(format!("cannot read `{}`: {error}", path.display()))
        })?;
        let path = std::path::absolute(path).map_err(|error| {
            ConfigError::Io(format!("cannot read `{}`: {error}", path.display()))
        })?;
        let dir = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);
        Self::parse(&dir, &path.display().to_string(), &text)
    }

    /// Reads `text`, a configuration in the folder `dir`, named `name` in
    /// diagnostics.
    pub fn parse(dir: &Path, name: &str, text: &str) -> Result<Self, ConfigError> {
        let mut source_map = SourceMap::new();
        let file = source_map.add_file(name, text);
        let mut diags = Diags::new();
        let config = toml::read(file, text, &mut diags)
            .and_then(|table| Reader::new(dir, file, &mut diags).read(&table));
        match config {
            Some(config) if !diags.has_errors() => Ok(config),
            _ => Err(ConfigError::Invalid { source_map, diags }),
        }
    }

    /// Whether `name` is to be left out.
    pub fn skips(&self, name: &str) -> bool {
        self.skip
            .iter()
            .any(|pattern| match pattern.strip_suffix('*') {
                Some(prefix) => name.starts_with(prefix),
                None => pattern == name,
            })
    }

    /// Whether `name` is one to bind: it has one of the prefixes (or there
    /// are none) and is not skipped.
    pub fn binds(&self, name: &str) -> bool {
        (self.prefixes.is_empty()
            || self
                .prefixes
                .iter()
                .any(|prefix| name.starts_with(prefix.as_str())))
            && !self.skips(name)
    }

    /// The Lilac name configured for the C name `name`.
    pub fn renamed(&self, name: &str) -> Option<&str> {
        self.rename
            .iter()
            .find(|(from, _)| from == name)
            .map(|(_, to)| to.as_str())
    }

    /// The type configured for the constant `name`: the longest key that is
    /// the name or a prefix of it.
    pub fn constant_type(&self, name: &str) -> Option<&str> {
        self.constants
            .iter()
            .filter(|(key, _)| name.starts_with(key.as_str()))
            .max_by_key(|(key, _)| key.len())
            .map(|(_, ty)| ty.as_str())
    }
}

/// Checks a read table against the schema.
struct Reader<'a> {
    dir: &'a Path,
    file: FileId,
    diags: &'a mut Diags,
}

/// A setting that has to be present, with where to report its absence.
fn missing(file: FileId, what: &str) -> Diagnostic {
    Diagnostic::error(codes::E081, format!("`bindings.toml` has no {what}")).label(
        Span::new(0, 0, file),
        true,
        "",
    )
}

impl<'a> Reader<'a> {
    fn new(dir: &'a Path, file: FileId, diags: &'a mut Diags) -> Self {
        Self { dir, file, diags }
    }

    fn read(mut self, table: &Table) -> Option<Config> {
        let mut config = Config {
            dir: self.dir.to_path_buf(),
            headers: Vec::new(),
            include: Vec::new(),
            prefixes: Vec::new(),
            targets: Vec::new(),
            clang_args: Vec::new(),
            flags: Vec::new(),
            skip: Vec::new(),
            output: self.dir.to_path_buf(),
            namespace: None,
            tests: None,
            constants: Vec::new(),
            rename: Vec::new(),
        };
        let mut tests_span = None;
        for entry in &table.entries {
            let Some(section) = self.section(entry) else {
                continue;
            };
            match entry.key.as_str() {
                "bindings" => self.bindings(section, &mut config),
                "output" => tests_span = self.output(section, &mut config),
                "constants" => config.constants = self.string_table(section, "constants", false),
                _ => config.rename = self.string_table(section, "rename", true),
            }
        }
        if table.get("bindings").is_none() {
            self.diags.emit(missing(self.file, "`[bindings]` section"));
            return None;
        }
        if config.headers.is_empty() && !self.diags.has_errors() {
            self.diags
                .emit(missing(self.file, "`headers` in `[bindings]`"));
        }
        if config.targets.is_empty() && !self.diags.has_errors() {
            self.diags
                .emit(missing(self.file, "`targets` in `[bindings]`"));
        }
        if let (Some(span), None) = (tests_span, &config.namespace) {
            self.diags.emit(
                Diagnostic::error(codes::E081, "`tests` needs `namespace` in `[output]`")
                    .label(span, true, "")
                    .note("the layout tests name each type by the namespace the bindings are mounted as"),
            );
        }
        Some(config)
    }

    /// The table a top-level entry holds, or `None` after reporting it.
    fn section<'t>(&mut self, entry: &'t Entry) -> Option<&'t Table> {
        if !SECTIONS.contains(&entry.key.as_str()) {
            let diagnostic = Diagnostic::error(
                codes::E081,
                format!("unknown section `{}`", entry.key),
            )
            .label(entry.key_span, true, "");
            self.diags
                .emit(match closest(&entry.key, SECTIONS.iter().copied()) {
                    Some(name) => diagnostic.suggest(entry.key_span, name),
                    None => diagnostic.note(format!("the sections are {}", list(SECTIONS))),
                });
            return None;
        }
        let ValueKind::Table(table) = &entry.value.kind else {
            self.diags.emit(
                Diagnostic::error(
                    codes::E081,
                    format!("`{}` is a section, not a value", entry.key),
                )
                .label(entry.key_span, true, "")
                .note(format!(
                    "write it as `[{}]` with its settings below",
                    entry.key
                )),
            );
            return None;
        };
        Some(table)
    }

    fn unknown_key(&mut self, section: &str, entry: &Entry, keys: &[&str]) {
        let diagnostic = Diagnostic::error(
            codes::E081,
            format!("unknown setting `{}` in `[{section}]`", entry.key),
        )
        .label(entry.key_span, true, "");
        self.diags
            .emit(match closest(&entry.key, keys.iter().copied()) {
                Some(name) => diagnostic.suggest(entry.key_span, name),
                None => diagnostic.note(format!("`[{section}]` takes {}", list(keys))),
            });
    }

    fn bindings(&mut self, table: &Table, config: &mut Config) {
        for entry in &table.entries {
            match entry.key.as_str() {
                "headers" => config.headers = self.strings(entry),
                "include" => {
                    config.include = self
                        .strings(entry)
                        .iter()
                        .map(|path| self.dir.join(path))
                        .collect();
                }
                "prefixes" => config.prefixes = self.strings(entry),
                "targets" => config.targets = self.targets(entry),
                "clang-args" => config.clang_args = self.strings(entry),
                "flags" => config.flags = self.strings(entry),
                "skip" => config.skip = self.strings(entry),
                _ => self.unknown_key("bindings", entry, BINDINGS_KEYS),
            }
        }
    }

    /// Reads `[output]`, returning the span of `tests` when it is set.
    fn output(&mut self, table: &Table, config: &mut Config) -> Option<Span> {
        let mut tests = None;
        for entry in &table.entries {
            match entry.key.as_str() {
                "dir" => {
                    if let Some(dir) = self.string(entry) {
                        config.output = self.dir.join(dir);
                    }
                }
                "namespace" => {
                    if let Some(namespace) = self.string(entry) {
                        if namespace.split('.').all(is_identifier) {
                            config.namespace = Some(namespace);
                        } else {
                            self.diags.emit(
                                Diagnostic::error(
                                    codes::E081,
                                    format!("namespace `{namespace}` is not a dotted name"),
                                )
                                .label(entry.value.span, true, "")
                                .note("a namespace is identifiers joined by `.`, such as `SDL.C`"),
                            );
                        }
                    }
                }
                "tests" => {
                    if let Some(dir) = self.string(entry) {
                        config.tests = Some(self.dir.join(dir));
                        tests = Some(entry.key_span);
                    }
                }
                _ => self.unknown_key("output", entry, OUTPUT_KEYS),
            }
        }
        tests
    }

    /// A table of strings (`[constants]`, `[rename]`); `names` checks each
    /// value is a Lilac name.
    fn string_table(&mut self, table: &Table, section: &str, names: bool) -> Vec<(String, String)> {
        let mut pairs = Vec::new();
        for entry in &table.entries {
            let Some(value) = self.string(entry) else {
                continue;
            };
            if names && (!is_identifier(&value) || lilac_lex::keyword(&value).is_some()) {
                self.diags.emit(
                    Diagnostic::error(
                        codes::E081,
                        format!("`{value}` is not a name in `[{section}]`"),
                    )
                    .label(entry.value.span, true, "")
                    .note("a Lilac name is letters, digits and `_`, not a keyword"),
                );
                continue;
            }
            pairs.push((entry.key.clone(), value));
        }
        pairs
    }

    fn string(&mut self, entry: &Entry) -> Option<String> {
        if let ValueKind::String(text) = &entry.value.kind {
            if !text.is_empty() {
                return Some(text.clone());
            }
        }
        self.diags.emit(
            Diagnostic::error(codes::E081, format!("`{}` takes a string", entry.key)).label(
                entry.value.span,
                true,
                "",
            ),
        );
        None
    }

    fn strings(&mut self, entry: &Entry) -> Vec<String> {
        let ValueKind::Array(items) = &entry.value.kind else {
            self.diags.emit(
                Diagnostic::error(
                    codes::E081,
                    format!("`{}` takes an array of strings", entry.key),
                )
                .label(entry.value.span, true, ""),
            );
            return Vec::new();
        };
        let mut strings = Vec::new();
        for item in items {
            match &item.kind {
                ValueKind::String(text) if !text.is_empty() => strings.push(text.clone()),
                _ => {
                    self.diags.emit(
                        Diagnostic::error(
                            codes::E081,
                            format!("`{}` takes an array of strings", entry.key),
                        )
                        .label(item.span, true, "not a string"),
                    );
                }
            }
        }
        strings
    }

    fn targets(&mut self, entry: &Entry) -> Vec<Target> {
        let ValueKind::Array(items) = &entry.value.kind else {
            self.diags.emit(
                Diagnostic::error(codes::E081, "`targets` takes an array of target triples").label(
                    entry.value.span,
                    true,
                    "",
                ),
            );
            return Vec::new();
        };
        let mut targets: Vec<Target> = Vec::new();
        for item in items {
            let ValueKind::String(text) = &item.kind else {
                self.diags.emit(
                    Diagnostic::error(codes::E081, "`targets` takes an array of target triples")
                        .label(item.span, true, "not a string"),
                );
                continue;
            };
            let target = match Target::parse(text) {
                Ok(target) => target,
                Err(error) => {
                    self.diags.emit(
                        Diagnostic::error(
                            codes::E081,
                            format!("`{text}` is not a target: {error}"),
                        )
                        .label(item.span, true, ""),
                    );
                    continue;
                }
            };
            if !matches!(target.os, Os::Linux | Os::Windows | Os::Macos) {
                self.diags.emit(
                    Diagnostic::error(
                        codes::E081,
                        format!("`{text}` has no operating system to bind"),
                    )
                    .label(item.span, true, "")
                    .note("bindings are generated for Windows, Linux and macOS targets"),
                );
                continue;
            }
            if let Some(same) = targets
                .iter()
                .find(|other| other.os == target.os && other.arch == target.arch)
            {
                self.diags.emit(
                    Diagnostic::error(
                        codes::E081,
                        format!(
                            "`{text}` has the system and architecture of `{}`",
                            same.to_triple()
                        ),
                    )
                    .label(item.span, true, "")
                    .note(
                        "the bindings tell targets apart by `@builtin.Target.os` and `.arch` only",
                    ),
                );
                continue;
            }
            targets.push(target);
        }
        targets
    }
}

/// Whether `name` is a Lilac identifier.
pub fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn list(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    match quoted.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}
