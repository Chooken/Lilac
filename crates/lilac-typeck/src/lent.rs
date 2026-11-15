//! Lent references (`lent T`, `docs/errors/E084.md`): a reference a
//! function is given for the call only, which it may change through but
//! never keeps.
//!
//! A lent reference is a `ref` (`TypeRef::is_ref` is set too), so
//! lowering, layouts and the C ABI see a pointer; only typeck and the
//! ownership pass tell it apart. It is written only on a parameter
//! ([`Checker::resolve_param_syntax`]: a function's or a function type's),
//! and the bare `self` is one. What is reached through one is lent
//! ([`is_lent_place`]): its fields and array elements, but not what a
//! `ref` field inside it points at, which is not part of it. A `ref` taken
//! of a lent place is lent (`TypeRef::is_lent`), and so is a reference a
//! call hands back after it was given a lent one, when the lent value
//! holds the type handed back by value ([`Checker::hands_back_lent`],
//! `Checker::call_value`): it may point into it.
//!
//! A lent reference goes where a `readonly` one may, and is written
//! through besides: to a `lent` or `readonly` parameter, a method with the
//! bare `self` or `self: readonly T`, or an intrinsic (which keeps
//! nothing); into a local or a capture, which is lent from then on; into a
//! scoped structure's field; and back through an out. Anything that would
//! keep it past the call (an ordinary field, a global, a `ref` variable
//! that is not lent, a `ref` parameter) is `E084`. So the ownership pass
//! ends a borrow given to a `lent` or `readonly` parameter with the call
//! when the call hands back no reference or scoped value (`places.rs`),
//! and the caller's variable may move after.

use std::collections::HashSet;

use lilac_ast::Type as AstType;
use lilac_error::{codes, Diagnostic, ErrorGuaranteed};
use lilac_hir::{HirExpr, HirExprKind};
use lilac_span::Span;
use lilac_ty::{TypeId, TypeKind, TypeRef};

use crate::body::FnCx;
use crate::readonly::root_local;
use crate::Checker;

/// Whether `place` is reached through a lent reference: it is read
/// through one, or is a field of a place that is. What a `ref` field of a
/// lent value points at is not: that memory is not the lent value's.
pub(crate) fn is_lent_place(place: &HirExpr) -> bool {
    match &place.kind {
        HirExprKind::Field { base, .. }
        | HirExprKind::Assumed {
            base: Some(base), ..
        } => is_lent_place(base),
        HirExprKind::Deref(inner) => inner.ty.is_lent,
        _ => false,
    }
}

/// Whether `value` is lent: a reference that is lent, or a value that is
/// a place reached through one (so a `ref` of it would be). A reference
/// read from a `ref` field of a lent value is the one the field holds,
/// which points elsewhere.
pub(crate) fn is_lent_value(value: &HirExpr) -> bool {
    if value.ty.is_ref {
        value.ty.is_lent
    } else {
        is_lent_place(value)
    }
}

/// Whether a reference `value` is lent and the slot `want` would keep
/// it: a `ref` or `readonly` one that is not lent itself.
pub(crate) fn kept(value: &HirExpr, want: TypeRef) -> bool {
    want.is_ref && !want.is_lent && value.ty.is_ref && is_lent_value(value)
}

impl Checker<'_> {
    /// Whether a value of `outer` may hold an `inner` in its own bytes: it
    /// is one, or one of its fields, payloads or elements does, by value.
    /// A reference into a value of `outer` can point at an `inner` only
    /// then. A type not laid out (a template's) holds nothing known.
    pub(crate) fn holds_by_value(&self, outer: TypeId, inner: TypeId) -> bool {
        let mut seen = HashSet::new();
        let mut stack = vec![outer];
        while let Some(ty) = stack.pop() {
            if ty == inner {
                return true;
            }
            if !seen.insert(ty) {
                continue;
            }
            if let TypeKind::Array { elem, .. } = self.types.kind(ty) {
                stack.push(*elem);
                continue;
            }
            let slots: Vec<TypeRef> = match (self.fields_of(ty), self.variants_of(ty)) {
                (Some(fields), _) => fields.into_iter().map(|(_, slot)| slot).collect(),
                (None, Some(variants)) => {
                    variants.into_iter().filter_map(|(_, slot)| slot).collect()
                }
                (None, None) => Vec::new(),
            };
            stack.extend(slots.iter().filter(|slot| !slot.is_ref).map(|slot| slot.id));
        }
        false
    }

    /// Whether the reference `out` a call hands back may point into the
    /// lent reference `arg` it was given (as `lent` or `readonly`): then it
    /// is lent too. A `ref unknown` is only an address.
    pub(crate) fn hands_back_lent(&self, arg: TypeRef, out: TypeRef) -> bool {
        arg.is_ref
            && arg.is_lent
            && out.is_ref
            && !self.types.is_opaque_ref(out)
            && self.holds_by_value(arg.id, out.id)
    }

    /// The type syntax of a parameter (a function's, or a function
    /// type's): `lent T` is allowed here, and `readonly T` as in every
    /// slot that declares a reference ([`Checker::resolve_slot_syntax`]).
    pub(crate) fn resolve_param_syntax(&mut self, ty: &AstType) -> TypeRef {
        if !ty.is_lent {
            return self.resolve_slot_syntax(ty);
        }
        let resolved = self.resolve_shape(ty);
        if resolved.is_error() {
            return resolved;
        }
        if self.types.is_opaque_ref(resolved) {
            let shown = self.show(resolved.plain());
            self.diags.emit(
                Diagnostic::error(codes::E084, format!("`{shown}` cannot be lent"))
                    .label(ty.span, true, "`lent` takes a value type")
                    .help(format!(
                        "`{shown}` reaches nothing through it to change: write `{shown}`"
                    )),
            );
            return resolved.plain();
        }
        resolved.with_lent(true)
    }

    /// `E084` for `lent` written where no parameter is declared, at `ty`:
    /// the type recovers as the `ref` it also is.
    pub(crate) fn lent_misplaced(&mut self, ty: &AstType) {
        let keyword = Span::new(ty.span.lo.0, ty.span.lo.0 + 4, ty.span.file);
        self.diags.emit(
            Diagnostic::error(codes::E084, "`lent` cannot be written here")
                .label(keyword, true, "this holds a plain `ref`")
                .help(
                    "only a parameter is lent: it lasts for the call. Write `ref` to keep a \
                     reference here",
                ),
        );
    }

    /// `value` passed to the lent slot `want`: a reference of its type
    /// passes as it is (a plain `ref` may be lent, and a lent one stays
    /// lent). A readonly one may not be changed through, so it is `E082`.
    pub(crate) fn lent_arg(&mut self, value: HirExpr, want: TypeRef, want_span: Span) -> HirExpr {
        if value.ty.is_error() {
            return value;
        }
        if value.ty.is_ref && value.ty.id == want.id {
            if value.ty.is_readonly {
                self.readonly_into_ref(&value, want_span);
                return HirExpr::poison(value.span);
            }
            return value;
        }
        self.ref_mismatch(want, &value, want_span);
        HirExpr::poison(value.span)
    }

    /// `E084` for the lent `value` passed to a `ref` parameter
    /// (`want_span`), which may keep it.
    pub(crate) fn lent_as_ref(
        &mut self,
        fcx: &FnCx,
        value: &HirExpr,
        want_span: Span,
    ) -> ErrorGuaranteed {
        let diagnostic =
            Diagnostic::error(codes::E084, "a lent reference cannot be passed as `ref`")
                .label(
                    value.span,
                    true,
                    "this is lent: it lasts only for this call",
                )
                .label(
                    want_span,
                    false,
                    "a `ref` parameter may keep what it is given",
                );
        let diagnostic = self
            .lent_origin(fcx, value, diagnostic)
            .help("if the function called does not keep it, declare its parameter `lent`");
        self.diags.emit(diagnostic)
    }

    /// `E084` for the lent `value` given to `what` at `want_span` (a
    /// variable, an out, a field, a global, a cast), which outlives the
    /// call it was lent for.
    pub(crate) fn lent_kept(
        &mut self,
        fcx: Option<&FnCx>,
        value: &HirExpr,
        want_span: Span,
        what: &str,
    ) -> ErrorGuaranteed {
        let diagnostic = Diagnostic::error(
            codes::E084,
            format!("a lent reference cannot be kept in {what}"),
        )
        .label(
            value.span,
            true,
            "this is lent: it lasts only for this call",
        )
        .label(want_span, false, "this may outlive the call");
        let diagnostic = match fcx {
            Some(fcx) => self.lent_origin(fcx, value, diagnostic),
            None => diagnostic,
        };
        self.diags.emit(diagnostic)
    }

    /// `E084` for the method `method` of `owner`, whose receiver is
    /// `self: ref …`, called on the lent `receiver`.
    pub(crate) fn lent_receiver(
        &mut self,
        fcx: &FnCx,
        receiver: &HirExpr,
        method: &str,
        owner: &str,
        member_span: Span,
    ) -> ErrorGuaranteed {
        let diagnostic = Diagnostic::error(
            codes::E084,
            format!("`{method}` may keep its receiver, which is lent here"),
        )
        .label(member_span, true, format!("takes `self: ref {owner}`"))
        .label(receiver.span, false, "lent: it lasts only for this call");
        let diagnostic = self.lent_origin(fcx, receiver, diagnostic).help(format!(
            "if `{method}` does not keep its receiver, take a bare `self`"
        ));
        self.diags.emit(diagnostic)
    }

    /// `E084` for the lent `operand` given to `hook` at `span`, which
    /// takes it as `ref`; `noun` names what the operand is to the hook
    /// (an operator's "operand", a format hole's "value").
    pub(crate) fn lent_operand(
        &mut self,
        operand: &HirExpr,
        hook: &str,
        noun: &str,
        span: Span,
    ) -> ErrorGuaranteed {
        let diagnostic = Diagnostic::error(
            codes::E084,
            format!("`{hook}` takes this {noun} as `ref`, which may keep it"),
        )
        .label(
            operand.span,
            true,
            "this is lent: it lasts only for this call",
        );
        let diagnostic = if span == operand.span {
            diagnostic
        } else {
            diagnostic.label(span, false, format!("calls `{hook}`"))
        };
        self.diags.emit(diagnostic.help(format!(
            "if `{hook}` does not keep it, declare its {noun} `readonly` or `lent`"
        )))
    }

    /// Names the lent parameter or local `value` is reached through, when
    /// one is.
    fn lent_origin(&self, fcx: &FnCx, value: &HirExpr, diagnostic: Diagnostic) -> Diagnostic {
        let Some(local) = root_local(value) else {
            return diagnostic;
        };
        let local_info = &fcx.locals[local.0 as usize];
        if !local_info.ty.is_lent || local_info.name.is_empty() {
            return diagnostic;
        }
        let name = &local_info.name;
        if !fcx.params.contains(&local) {
            let text = format!("`{name}` points into a lent reference");
            return diagnostic.label(fcx.decl_span(local), false, text);
        }
        let ty = self.show(local_info.ty.plain());
        let (label, keep) = if name == "self" {
            (
                "a bare `self` is lent to the method".to_string(),
                format!("to keep it, declare `self: {ty}`"),
            )
        } else {
            (
                format!("`{name}` is declared `lent` here"),
                format!("to keep it, declare `{name}: {ty}`"),
            )
        };
        diagnostic
            .label(fcx.decl_span(local), false, label)
            .help(keep)
    }
}
