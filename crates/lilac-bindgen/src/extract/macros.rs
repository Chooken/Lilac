//! Object-like `#define`s. libclang keeps no macro values, so a second
//! parse of the headers ends with a probe per macro
//! (`static __auto_type lilac_probe_N = NAME;`): libclang's evaluator gives
//! the probe's value, and its initializer's type the constant's type.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use clang::token::TokenKind;
use clang::{Entity, EntityKind, EvaluationResult, TranslationUnit, Type};

use super::items::mask;
use super::{Doc, Extractor, Pending, Use};
use crate::docs;
use crate::ty::Ty;

/// Why a macro has no binding when it is not a constant.
const NOT_CONSTANT: &str = "a macro whose value is not a constant";

/// The `#define`s directly after a flags typedef: they take its type
/// while their names share the first one's group (`SDL_WINDOW_`).
pub(super) struct FlagsRun {
    /// The flags type's Lilac name.
    ty: String,
    /// Its width.
    bits: usize,
    /// The first name's group, once a macro has followed.
    prefix: Option<String>,
}

impl FlagsRun {
    pub(super) fn new(ty: String, bits: usize) -> Self {
        Self {
            ty,
            bits,
            prefix: None,
        }
    }

    /// Whether the macro `name` continues the run; the first one sets the
    /// group the rest must share.
    fn takes(&mut self, name: &str, prefixes: &[String]) -> bool {
        if let Some(prefix) = &self.prefix {
            name.starts_with(prefix.as_str())
        } else {
            self.prefix = Some(group_prefix(name, prefixes));
            true
        }
    }
}

/// The group of a constant's name: the library prefix it starts with
/// and the next word with its `_` (`SDL_WINDOW_FULLSCREEN` is in
/// `SDL_WINDOW_`), else the whole name.
fn group_prefix(name: &str, prefixes: &[String]) -> String {
    let library = prefixes
        .iter()
        .filter(|prefix| name.starts_with(prefix.as_str()))
        .map(String::len)
        .max()
        .unwrap_or(0);
    match name[library..].find('_') {
        Some(at) => name[..=library + at].to_owned(),
        None => name.to_owned(),
    }
}

/// The probe file: the headers, then one probe per macro.
pub(super) fn probe_file(includes: &str, names: &[String]) -> String {
    let mut text = includes.to_owned();
    for (index, name) in names.iter().enumerate() {
        let _ = writeln!(text, "static __auto_type lilac_probe_{index} = {name};");
    }
    text
}

/// Each probed macro's probe in the probe file, by macro name.
pub(super) fn probes<'tu>(
    unit: &'tu TranslationUnit<'tu>,
    names: &[String],
) -> HashMap<String, Entity<'tu>> {
    let mut probes = HashMap::new();
    for entity in unit.get_entity().get_children() {
        if entity.get_kind() != EntityKind::VarDecl {
            continue;
        }
        let Some(name) = entity.get_name() else {
            continue;
        };
        let Some(index) = name
            .strip_prefix("lilac_probe_")
            .and_then(|index| index.parse::<usize>().ok())
        else {
            continue;
        };
        if let Some(macro_name) = names.get(index) {
            probes.insert(macro_name.clone(), entity);
        }
    }
    probes
}

/// The tokens of `entity`'s source: whether each is a literal, and its
/// spelling.
pub(super) fn tokens(entity: Entity) -> Vec<(bool, String)> {
    let Some(range) = entity.get_range() else {
        return Vec::new();
    };
    range
        .tokenize()
        .into_iter()
        .map(|token| (token.get_kind() == TokenKind::Literal, token.get_spelling()))
        .collect()
}

/// The one hex literal of `tokens`, when there is exactly one and it is
/// `value` (C's suffixes dropped), so a binding keeps C's spelling.
pub(super) fn hex_spelling(tokens: &[(bool, String)], value: u64) -> Option<String> {
    let mut hex = tokens.iter().filter(|(literal, spelling)| {
        *literal && (spelling.starts_with("0x") || spelling.starts_with("0X"))
    });
    let (_, spelling) = hex.next()?;
    if hex.next().is_some() {
        return None;
    }
    let digits = spelling[2..].trim_end_matches(['u', 'U', 'l', 'L']);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let parsed = u64::from_str_radix(digits, 16).ok()?;
    (parsed == value).then(|| format!("0x{digits}"))
}

/// Whether a macro's body can stand as an initializer without breaking
/// the probes after it: its brackets close, and it holds no braces,
/// statements or directives.
fn probe_safe(body: &[(bool, String)]) -> bool {
    let mut depth: Vec<&str> = Vec::new();
    for (literal, spelling) in body {
        if *literal {
            continue;
        }
        match spelling.as_str() {
            "(" => depth.push(")"),
            "[" => depth.push("]"),
            ")" | "]" => {
                if depth.pop() != Some(spelling.as_str()) {
                    return false;
                }
            }
            "{" | "}" | ";" | "#" | "##" => return false,
            _ => {}
        }
    }
    depth.is_empty()
}

/// A string as a Lilac literal of its bytes and a terminating NUL.
fn c_string_literal(bytes: &[u8]) -> String {
    let mut text = String::from("\"");
    for &byte in bytes {
        match byte {
            b'"' => text.push_str("\\\""),
            b'\\' => text.push_str("\\\\"),
            0x20..=0x7E => text.push(char::from(byte)),
            _ => {
                let _ = write!(text, "\\x{byte:02X}");
            }
        }
    }
    text.push_str("\\x00\"");
    text
}

/// A float as a Lilac literal that reads back as it: shortest for its
/// width.
fn float_literal(value: f64, single: bool) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    if single {
        // The value was a `float` widened, so the nearest `f32` is it.
        let narrow: f32 = value.to_string().parse().ok()?;
        return Some(format!("{narrow:?}"));
    }
    Some(format!("{value:?}"))
}

impl Extractor<'_> {
    /// The macros to probe, in order: object-like ones the configuration
    /// binds whose bodies can stand as an initializer.
    pub(super) fn probed_macros(&self, entities: &[(String, Entity)]) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut names = Vec::new();
        for (_, entity) in entities {
            if entity.get_kind() != EntityKind::MacroDefinition
                || entity.is_builtin_macro()
                || entity.is_function_like_macro()
            {
                continue;
            }
            let Some(name) = entity.get_name() else {
                continue;
            };
            if !self.config.binds(&name) || seen.contains(&name) {
                continue;
            }
            let all = tokens(*entity);
            let body = all.get(1..).unwrap_or_default();
            if body.is_empty() || !probe_safe(body) {
                continue;
            }
            seen.insert(name.clone());
            names.push(name);
        }
        names
    }

    /// A `#define`: a constant when it is one, else listed.
    pub(super) fn macro_definition<'tu>(
        &mut self,
        header: &str,
        entity: Entity<'tu>,
        probes: &HashMap<String, Entity<'tu>>,
    ) {
        let Some(name) = entity.get_name() else {
            return;
        };
        let continues = match &mut self.flags_run {
            Some(run) => run.takes(&name, &self.config.prefixes),
            None => false,
        };
        let run = if continues {
            self.flags_run
                .as_ref()
                .map(|run| (run.ty.clone(), run.bits))
        } else {
            self.flags_run = None;
            None
        };
        if entity.is_builtin_macro()
            || !self.config.binds(&name)
            || !self.done.insert(format!("macro {name}"))
        {
            return;
        }
        if entity.is_function_like_macro() {
            self.skip(header, &name, "a function-like macro");
            return;
        }
        let all = tokens(entity);
        let body = all.get(1..).unwrap_or_default();
        if body.is_empty() {
            return;
        }
        let constant = match probes.get(&name) {
            Some(probe) => self.constant(&name, *probe, body, run),
            None => Err(NOT_CONSTANT.to_owned()),
        };
        match constant {
            Ok((ty, value)) => {
                let lilac = self.lilac_name(&name);
                let doc = Doc::new(self.macro_doc(header, entity), Self::c_name(&name, &lilac));
                let text = format!("{lilac}: {ty} => {value}");
                self.push(header, &name, Pending::plain(lilac, doc, text));
            }
            Err(reason) => self.skip(header, &name, reason),
        }
    }

    /// The doc comment of a `#define`, read from its header's text.
    fn macro_doc(&mut self, header: &str, entity: Entity) -> Option<String> {
        let location = entity.get_location()?.get_file_location();
        let path = location.file?.get_path();
        let lines = self.lines.entry(header.to_owned()).or_insert_with(|| {
            std::fs::read_to_string(&path)
                .map(|text| text.lines().map(str::to_owned).collect())
                .unwrap_or_default()
        });
        let line = usize::try_from(location.line).ok()?.checked_sub(1)?;
        docs::macro_comment(lines, line)
    }

    /// A macro's type and value: the configured type, else the flags
    /// type it follows, else its expression's.
    fn constant(
        &self,
        name: &str,
        probe: Entity,
        body: &[(bool, String)],
        run: Option<(String, usize)>,
    ) -> Result<(String, String), String> {
        let value = probe.evaluate().ok_or(NOT_CONSTANT)?;
        let expression = probe
            .get_children()
            .into_iter()
            .next()
            .and_then(|child| child.get_type());
        let (ty, bits) = match self.config.constant_type(name) {
            Some(configured) => self.configured(configured),
            None => match run {
                Some((ty, bits)) => (ty, Some(bits)),
                None => (self.value_type(&value, expression)?, None),
            },
        };
        let text = match value {
            EvaluationResult::SignedInteger(signed) => {
                let unsigned = u64::from_ne_bytes(signed.to_ne_bytes());
                integer_text(&ty, bits, body, signed < 0, signed, unsigned, expression)
            }
            EvaluationResult::UnsignedInteger(unsigned) => {
                let signed = i64::from_ne_bytes(unsigned.to_ne_bytes());
                integer_text(&ty, bits, body, false, signed, unsigned, expression)
            }
            EvaluationResult::Float(float) => {
                if bits.is_some() {
                    return Err("a float constant of a flags type".to_owned());
                }
                let single = ty == "CFloat" || ty == "Standard.Float32";
                float_literal(float, single).ok_or("an infinite or NaN float")?
            }
            EvaluationResult::String(text) if bits.is_none() => {
                format!("CString.literal({})", c_string_literal(text.as_bytes()))
            }
            _ => return Err(NOT_CONSTANT.to_owned()),
        };
        Ok((ty, text))
    }

    /// A configured constant type: a typedef of the headers by its
    /// binding, else a Lilac type as written; and its width if flags.
    fn configured(&self, configured: &str) -> (String, Option<usize>) {
        let ty = match self.typedefs.get(configured) {
            Some(Use::Type(lilac) | Use::FunctionPointer(lilac) | Use::Function(lilac)) => {
                lilac.clone()
            }
            Some(Use::Pointer(pointer)) => pointer.slot(),
            None => configured.to_owned(),
        };
        let bits = self.flag_widths.get(&ty).copied().or_else(|| {
            ty.strip_prefix("Standard.Bits")
                .and_then(|bits| bits.parse().ok())
        });
        (ty, bits)
    }

    /// The type of a constant from its value and expression.
    fn value_type(
        &self,
        value: &EvaluationResult,
        expression: Option<Type>,
    ) -> Result<String, String> {
        if matches!(value, EvaluationResult::String(_)) {
            return Ok("CString".to_owned());
        }
        let ty = expression.ok_or(NOT_CONSTANT)?;
        match self.map(ty) {
            Ok(Ty::Named(name)) => Ok(name),
            Ok(_) => Err("a pointer constant".to_owned()),
            Err(reason) => Err(format!("a constant of {reason}")),
        }
    }
}

/// An integer constant's literal: hex for flags or when C spells it in
/// hex, `Standard.true`/`false` for a `CBool`, else decimal.
fn integer_text(
    ty: &str,
    bits: Option<usize>,
    body: &[(bool, String)],
    negative: bool,
    signed: i64,
    unsigned: u64,
    expression: Option<Type>,
) -> String {
    if let Some(bits) = bits {
        let masked = mask(unsigned, bits);
        return hex_spelling(body, masked).unwrap_or_else(|| format!("0x{masked:X}"));
    }
    if ty == "CBool" {
        return if unsigned == 0 {
            "Standard.false"
        } else {
            "Standard.true"
        }
        .to_owned();
    }
    if negative {
        return signed.to_string();
    }
    let width = expression
        .and_then(|ty| ty.get_sizeof().ok())
        .map_or(64, |size| size * 8);
    hex_spelling(body, mask(unsigned, width)).unwrap_or_else(|| unsigned.to_string())
}

#[cfg(test)]
mod tests {
    use super::{c_string_literal, float_literal, group_prefix, hex_spelling, probe_safe};

    fn body(tokens: &[(bool, &str)]) -> Vec<(bool, String)> {
        tokens
            .iter()
            .map(|(literal, text)| (*literal, (*text).to_owned()))
            .collect()
    }

    #[test]
    fn hex_keeps_c_digits_that_verify() {
        let call = body(&[
            (false, "SDL_UINT64_C"),
            (false, "("),
            (true, "0x0000000000000020"),
            (false, ")"),
        ]);
        assert_eq!(
            hex_spelling(&call, 0x20).as_deref(),
            Some("0x0000000000000020")
        );
        assert_eq!(hex_spelling(&call, 0x21), None);
        assert_eq!(
            hex_spelling(&body(&[(true, "0x1Fu")]), 0x1F).as_deref(),
            Some("0x1F")
        );
        assert_eq!(
            hex_spelling(&body(&[(true, "0x1"), (false, "|"), (true, "0x2")]), 0x3),
            None
        );
        assert_eq!(hex_spelling(&body(&[(true, "16")]), 16), None);
    }

    #[test]
    fn groups_follow_the_library_prefix() {
        let prefixes = vec!["SDL_".to_owned()];
        assert_eq!(
            group_prefix("SDL_WINDOW_FULLSCREEN", &prefixes),
            "SDL_WINDOW_"
        );
        assert!(
            !"SDL_WINDOWPOS_UNDEFINED".starts_with(&group_prefix("SDL_WINDOW_HIDDEN", &prefixes))
        );
        assert_eq!(group_prefix("FLAG_A", &[]), "FLAG_");
        assert_eq!(group_prefix("SDL_ONE", &prefixes), "SDL_ONE");
    }

    #[test]
    fn probes_need_closed_brackets() {
        assert!(probe_safe(&body(&[
            (false, "("),
            (true, "1"),
            (false, ")")
        ])));
        assert!(!probe_safe(&body(&[(false, "("), (true, "1")])));
        assert!(!probe_safe(&body(&[(false, "{"), (false, "}")])));
        assert!(!probe_safe(&body(&[(false, ")"), (false, "(")])));
    }

    #[test]
    fn literals_read_back() {
        assert_eq!(
            c_string_literal(b"a\"b\\c\n\xFF{"),
            "\"a\\\"b\\\\c\\x0A\\xFF{\\x00\""
        );
        assert_eq!(float_literal(0.1, false).as_deref(), Some("0.1"));
        assert_eq!(
            float_literal(f64::from(0.1_f32), true).as_deref(),
            Some("0.1")
        );
        assert_eq!(float_literal(2.0, false).as_deref(), Some("2.0"));
        assert_eq!(float_literal(f64::INFINITY, false), None);
    }
}
