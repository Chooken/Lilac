//! Reading one target's declarations through libclang. The headers are
//! parsed once for their declarations and once more with a probe per
//! macro (`macros.rs`); the declarations are then named (`name_all`) and
//! walked in source order into units, whose docs are rendered last, once
//! every name a link may point at is known.

mod items;
mod macros;
mod records;
mod types;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};

use clang::diagnostic::Severity;
use clang::{Clang, Entity, EntityKind, Index, TranslationUnit};
use lilac_target::Target;

use crate::config::{Config, Language};
use crate::docs;
use crate::merge::Unit;
use crate::stubs::Scratch;
use crate::ty::Ty;

/// What one target's headers bind.
pub struct TargetOutput {
    /// Each output file's declarations, by file name (`video.lilac`).
    pub files: BTreeMap<String, Vec<Unit>>,
    /// The layout of every structure and either written, in order.
    pub layouts: Vec<Layout>,
    /// The declarations left out, in order.
    pub skipped: Vec<Skipped>,
}

/// A structure's or either's layout, for the layout tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Its Lilac name.
    pub lilac: String,
    /// How C names the type, when it can (`struct SDL_Rect`, `SDL_Point`).
    pub c_type: Option<String>,
    /// `sizeof`.
    pub size: usize,
    /// `_Alignof`.
    pub align: usize,
    /// Each named field's C name and byte offset.
    pub fields: Vec<(String, usize)>,
}

/// A declaration with no binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// The header declaring it (`SDL3/SDL_video.h`).
    pub header: String,
    /// Its C name.
    pub name: String,
    /// Why it is left out, as a phrase (`a function-like macro`).
    pub reason: String,
}

/// How a use of a bound typedef is written.
#[derive(Clone, Debug)]
enum Use {
    /// By the alias's name.
    Type(String),
    /// A data pointer: Lilac has no alias of a `ref`, so a use is the
    /// pointer written out.
    Pointer(Ty),
    /// The typedef is a function pointer and its alias the function type:
    /// a use is `ref F`.
    FunctionPointer(String),
    /// The typedef is a function type: a pointer to it is `ref F`.
    Function(String),
}

/// A doc waiting for every link's target to be known.
#[derive(Default)]
struct Doc {
    /// The raw comment.
    raw: Option<String>,
    /// The C name, when the Lilac one differs.
    c_name: Option<String>,
    /// The parameters' C and Lilac names.
    params: Vec<(String, String)>,
    /// Lines added after the converted doc.
    notes: Vec<String>,
}

impl Doc {
    fn new(raw: Option<String>, c_name: Option<String>) -> Self {
        Self {
            raw,
            c_name,
            ..Self::default()
        }
    }
}

/// A piece of a declaration's text.
enum Piece {
    /// Text as it is written.
    Text(String),
    /// A member's doc, indented under its type.
    Member(Doc),
}

/// A declaration waiting for its docs.
struct Pending {
    /// Its Lilac name.
    key: String,
    /// Its own doc.
    doc: Doc,
    /// The declaration, its members' docs in place.
    body: Vec<Piece>,
}

impl Pending {
    /// A declaration whose text has no member docs.
    fn plain(key: String, doc: Doc, text: String) -> Self {
        Self {
            key,
            doc,
            body: vec![Piece::Text(text)],
        }
    }
}

/// Reads the headers for one target.
pub fn extract(
    clang: &Clang,
    config: &Config,
    target: Target,
    scratch: &Scratch,
) -> Result<TargetOutput, String> {
    let index = Index::new(clang, false, false);
    let arguments = arguments(config, target, scratch);
    let includes = include_lines(&config.headers);
    let main = scratch.write("bindings.c", &includes)?;
    let unit = parse(&index, &main, &arguments, target)?;
    errors(&unit, target)?;
    let mut extractor = Extractor::new(config, target);
    for used in all_uses(config) {
        let mut other = Extractor::new(used, target);
        let entities = other.entities(&unit);
        other.name_all(&entities);
        extractor.adopt(other);
    }
    let entities = extractor.entities(&unit);
    extractor.name_all(&entities);
    let names = extractor.probed_macros(&entities);
    let probe = scratch.write("probe.c", &macros::probe_file(&includes, &names))?;
    let probe_unit = parse(&index, &probe, &arguments, target)?;
    let probes = macros::probes(&probe_unit, &names);
    extractor.emit_all(&entities, &probes);
    Ok(extractor.finish())
}

/// Every configuration `config` uses, through the ones it uses too, each
/// once.
fn all_uses(config: &Config) -> Vec<&Config> {
    let mut all: Vec<&Config> = Vec::new();
    for used in &config.uses {
        for config in all_uses(used).into_iter().chain([used]) {
            if !all.iter().any(|seen| seen.dir == config.dir) {
                all.push(config);
            }
        }
    }
    all
}

/// An `#include <…>` line per header.
pub fn include_lines(headers: &[String]) -> String {
    let mut lines = String::new();
    for header in headers {
        let _ = writeln!(lines, "#include <{header}>");
    }
    lines
}

/// libclang's arguments: no installed C library (the stubs stand in),
/// the include folders, the target and the configuration's own.
fn arguments(config: &Config, target: Target, scratch: &Scratch) -> Vec<String> {
    let language: &[&str] = match config.language {
        Language::C => &["-xc"],
        Language::Cpp => &["-xc++", "-std=c++17"],
    };
    let mut arguments: Vec<String> = language.iter().map(|&flag| flag.to_owned()).collect();
    arguments.extend([
        "-nostdinc".to_owned(),
        format!("-isystem{}", scratch.include().display()),
        format!("--target={}", target.to_triple()),
        "-ferror-limit=0".to_owned(),
    ]);
    arguments.extend(
        config
            .search_dirs()
            .iter()
            .map(|dir| format!("-I{}", dir.display())),
    );
    arguments.extend(config.clang_args.iter().cloned());
    arguments
}

fn parse<'i>(
    index: &'i Index,
    file: &Path,
    arguments: &[String],
    target: Target,
) -> Result<TranslationUnit<'i>, String> {
    index
        .parser(file)
        .arguments(arguments)
        .detailed_preprocessing_record(true)
        .skip_function_bodies(true)
        .keep_going(true)
        .parse()
        .map_err(|error| {
            format!(
                "libclang cannot read the headers for `{}`: {error}",
                target.to_triple()
            )
        })
}

/// Fails when the headers do not compile for `target`.
fn errors(unit: &TranslationUnit, target: Target) -> Result<(), String> {
    let errors: Vec<String> = unit
        .get_diagnostics()
        .iter()
        .filter(|diagnostic| matches!(diagnostic.get_severity(), Severity::Error | Severity::Fatal))
        .map(|diagnostic| format!("  {diagnostic}"))
        .collect();
    if errors.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the headers do not compile for `{}`:\n{}",
        target.to_triple(),
        errors.join("\n")
    ))
}

/// The declarations at the top level of `unit`, those in an `extern "C"`
/// block (C++) in its place, and the structures and unions of namespaces
/// (C++), which a top-level typedef may name (Slang's `SlangSession` is
/// `slang::IGlobalSession`).
fn top_level(unit: Entity) -> Vec<Entity> {
    let mut entities = Vec::new();
    for entity in unit.get_children() {
        match entity.get_kind() {
            EntityKind::LinkageSpec => entities.extend(top_level(entity)),
            EntityKind::Namespace => {
                entities.extend(top_level(entity).into_iter().filter(|inner| {
                    matches!(
                        inner.get_kind(),
                        EntityKind::StructDecl | EntityKind::UnionDecl
                    )
                }));
            }
            _ => entities.push(entity),
        }
    }
    entities
}

/// One target's walk over the headers.
struct Extractor<'a> {
    config: &'a Config,
    target: Target,
    /// The include folders, canonical.
    includes: Vec<PathBuf>,
    /// Each file seen: its header name when it is in an include folder
    /// and not skipped.
    headers: HashMap<PathBuf, Option<String>>,
    /// Each header's lines, read for macro docs.
    lines: HashMap<String, Vec<String>>,
    /// The bound typedefs by C name.
    typedefs: HashMap<String, Use>,
    /// The bound structures, unions and enums by USR: their Lilac names.
    tags: HashMap<String, String>,
    /// The C name each bound record and enum is named after, by its
    /// Lilac name.
    c_names: HashMap<String, String>,
    /// The typedefs naming a record or enum the way the record is named.
    same_named: HashSet<String>,
    /// The width of each flags type, by its Lilac name.
    flag_widths: HashMap<String, usize>,
    /// What has been written or skipped already: USRs and C names.
    done: HashSet<String>,
    /// The Lilac name of every C name written, for doc links.
    links: HashMap<String, String>,
    /// Each output file's declarations.
    pending: BTreeMap<String, Vec<Pending>>,
    layouts: Vec<Layout>,
    skipped: Vec<Skipped>,
    /// The flags typedef whose `#define`s directly follow, if any.
    flags_run: Option<macros::FlagsRun>,
    /// Docs of typedefs naming a record or enum not yet written, by its
    /// Lilac name.
    later_docs: HashMap<String, String>,
}

impl<'a> Extractor<'a> {
    fn new(config: &'a Config, target: Target) -> Self {
        Self {
            config,
            target,
            includes: config
                .include
                .iter()
                .filter_map(|dir| dir.canonicalize().ok())
                .collect(),
            headers: HashMap::new(),
            lines: HashMap::new(),
            typedefs: HashMap::new(),
            tags: HashMap::new(),
            c_names: HashMap::new(),
            same_named: HashSet::new(),
            flag_widths: HashMap::new(),
            done: HashSet::new(),
            links: HashMap::new(),
            pending: BTreeMap::new(),
            layouts: Vec::new(),
            skipped: Vec::new(),
            flags_run: None,
            later_docs: HashMap::new(),
        }
    }

    /// The top-level declarations and macros of the headers, each with its
    /// header, in source order: headers in the order they are first met,
    /// each by offset.
    fn entities<'tu>(&mut self, unit: &'tu TranslationUnit<'tu>) -> Vec<(String, Entity<'tu>)> {
        let mut ranks: HashMap<String, usize> = HashMap::new();
        let mut entities = Vec::new();
        for entity in top_level(unit.get_entity()) {
            if matches!(
                entity.get_kind(),
                EntityKind::MacroExpansion | EntityKind::InclusionDirective
            ) {
                continue;
            }
            let Some((header, offset)) = self.position(entity) else {
                continue;
            };
            let next = ranks.len();
            let rank = *ranks.entry(header.clone()).or_insert(next);
            entities.push((rank, offset, header, entity));
        }
        entities.sort_by_key(|(rank, offset, ..)| (*rank, *offset));
        entities
            .into_iter()
            .map(|(_, _, header, entity)| (header, entity))
            .collect()
    }

    /// Takes the names `used` gave the types of the bindings it is for, so
    /// a use of one here is written by that name (through the namespace's
    /// `using`) and nothing of them is written again.
    fn adopt(&mut self, used: Extractor) {
        for (name, usage) in &used.typedefs {
            if let Use::Type(lilac) | Use::FunctionPointer(lilac) = usage {
                self.links.insert(name.clone(), lilac.clone());
            }
        }
        for (lilac, name) in &used.c_names {
            self.links.insert(name.clone(), lilac.clone());
        }
        self.typedefs.extend(used.typedefs);
        self.tags.extend(used.tags);
        self.same_named.extend(used.same_named);
        self.flag_widths.extend(used.flag_widths);
    }

    /// The header and offset of `entity`, when it is in one of ours.
    fn position(&mut self, entity: Entity) -> Option<(String, u32)> {
        let location = entity.get_location()?.get_file_location();
        let path = location.file?.get_path();
        let header = self.header_of(&path)?;
        Some((header, location.offset))
    }

    /// The header name of the file at `path`: its path below an include
    /// folder, with `/`s, unless the configuration skips it.
    fn header_of(&mut self, path: &Path) -> Option<String> {
        if let Some(header) = self.headers.get(path) {
            return header.clone();
        }
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let header = self.includes.iter().find_map(|dir| {
            let relative = canonical.strip_prefix(dir).ok()?;
            let parts: Vec<String> = relative
                .iter()
                .map(|part| part.to_string_lossy().into_owned())
                .collect();
            Some(parts.join("/"))
        });
        let header = header.filter(|header| {
            let file_name = header.rsplit('/').next().unwrap_or(header);
            !self.config.skips(file_name)
        });
        self.headers.insert(path.to_path_buf(), header.clone());
        header
    }

    /// The Lilac name of the C name `name`: the configured one, else the
    /// name, with a `_` after a keyword.
    fn lilac_name(&self, name: &str) -> String {
        match self.config.renamed(name) {
            Some(renamed) => renamed.to_owned(),
            None => local_name(name),
        }
    }

    /// The C name to state in a doc, when `lilac` differs from it.
    fn c_name(name: &str, lilac: &str) -> Option<String> {
        (name != lilac).then(|| name.to_owned())
    }

    /// Notes `name` as left out of `header` because of `reason`.
    fn skip(&mut self, header: &str, name: &str, reason: impl Into<String>) {
        self.skipped.push(Skipped {
            header: header.to_owned(),
            name: name.to_owned(),
            reason: reason.into(),
        });
    }

    /// Adds a declaration to `header`'s file, linking its C name.
    fn push(&mut self, header: &str, c_name: &str, mut pending: Pending) {
        self.links.insert(c_name.to_owned(), pending.key.clone());
        if pending.doc.raw.is_none() {
            pending.doc.raw = self.later_docs.remove(&pending.key);
        }
        self.pending
            .entry(output_file(header, &self.config.prefixes))
            .or_default()
            .push(pending);
    }

    /// Writes every declaration in order.
    fn emit_all<'tu>(
        &mut self,
        entities: &[(String, Entity<'tu>)],
        probes: &HashMap<String, Entity<'tu>>,
    ) {
        for (header, entity) in entities {
            let kind = entity.get_kind();
            if kind != EntityKind::MacroDefinition {
                self.flags_run = None;
            }
            match kind {
                EntityKind::MacroDefinition => self.macro_definition(header, *entity, probes),
                EntityKind::StructDecl | EntityKind::UnionDecl => self.record(header, *entity),
                EntityKind::EnumDecl => self.enumeration(header, *entity),
                EntityKind::TypedefDecl => self.typedef(header, *entity),
                EntityKind::FunctionDecl => self.function(header, *entity),
                EntityKind::VarDecl => self.variable(header, *entity),
                _ => {}
            }
        }
    }

    /// The units, docs rendered now that every link's target is known.
    fn finish(self) -> TargetOutput {
        let link = |name: &str| self.links.get(name).cloned();
        let mut files = BTreeMap::new();
        for (file, pending) in &self.pending {
            let units = pending
                .iter()
                .map(|pending| Unit {
                    key: pending.key.clone(),
                    text: render(pending, &link),
                })
                .collect();
            files.insert(file.clone(), units);
        }
        TargetOutput {
            files,
            layouts: self.layouts,
            skipped: self.skipped,
        }
    }
}

/// A declaration with its docs, as `///` lines before it and its
/// members.
fn render(pending: &Pending, link: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = doc_lines(&doc_text(&pending.doc, link), "");
    for piece in &pending.body {
        match piece {
            Piece::Text(text) => out.push_str(text),
            Piece::Member(doc) => out.push_str(&doc_lines(&doc_text(doc, link), "    ")),
        }
    }
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

/// A doc's Markdown lines.
fn doc_text(doc: &Doc, link: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let context = docs::Context {
        params: &doc.params,
        c_name: doc.c_name.as_deref(),
        link,
    };
    let mut lines = docs::convert(doc.raw.as_deref(), &context);
    if !doc.notes.is_empty() {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.extend(doc.notes.iter().cloned());
    }
    lines
}

/// Markdown lines as `///` comments indented by `indent`, each ending in a
/// newline.
fn doc_lines(lines: &[String], indent: &str) -> String {
    let mut out = String::new();
    for line in lines {
        out.push_str(indent);
        if line.is_empty() {
            out.push_str("///\n");
        } else {
            out.push_str("/// ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// A C name as a Lilac local or member name: a keyword gets a `_`.
fn local_name(name: &str) -> String {
    if lilac_lex::keyword(name).is_some() {
        format!("{name}_")
    } else {
        name.to_owned()
    }
}

/// The output file of `header`: its file name less the first prefix it
/// starts with and its extension, lowercased (`SDL3/SDL_video.h` is
/// `video.lilac`).
pub fn output_file(header: &str, prefixes: &[String]) -> String {
    let file_name = header.rsplit('/').next().unwrap_or(header);
    let stem = file_name
        .rsplit_once('.')
        .map_or(file_name, |(stem, _)| stem);
    let stem = prefixes
        .iter()
        .find_map(|prefix| {
            stem.strip_prefix(prefix.as_str())
                .filter(|rest| !rest.is_empty())
        })
        .unwrap_or(stem);
    format!("{}.lilac", stem.to_lowercase())
}

/// An entity's USR, or its name when it has none.
fn usr(entity: Entity) -> String {
    entity
        .get_usr()
        .map(|usr| usr.0)
        .or_else(|| entity.get_name())
        .unwrap_or_default()
}

/// The children of `entity` that are parameters, in order.
fn params_of(entity: Entity) -> Vec<Entity> {
    if entity.get_kind() == EntityKind::FunctionDecl {
        return entity.get_arguments().unwrap_or_default();
    }
    entity
        .get_children()
        .into_iter()
        .filter(|child| child.get_kind() == EntityKind::ParmDecl)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::output_file;

    #[test]
    fn output_files_drop_the_prefix() {
        let prefixes = vec!["SDL_".to_owned()];
        assert_eq!(output_file("SDL3/SDL_video.h", &prefixes), "video.lilac");
        assert_eq!(output_file("SDL3/SDL.h", &prefixes), "sdl.lilac");
        assert_eq!(output_file("SDL_.h", &prefixes), "sdl_.lilac");
    }
}
