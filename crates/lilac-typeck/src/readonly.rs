//! Readonly references (`readonly T`, `docs/errors/E082.md`): a parameter
//! the function only reads, which the caller passes without `ref`.
//!
//! A readonly is a `ref` (`TypeRef::is_ref` is set too), so lowering,
//! layouts and the C ABI see a pointer; only typeck keeps it read. What is
//! reached through one is readonly ([`is_readonly_place`]). A `ref` taken
//! of such a place, read from a `ref` field inside one, or handed back by
//! a call that was given one, is a readonly value (`TypeRef::is_readonly`).
//! Writing through one, or passing one where a plain `ref` may change it,
//! is `E082`. Two places take one as it is: a `ref` out, rebound (the
//! caller's result is readonly again, since it passed one), and a `ref`
//! field of a scoped structure (a view of a readonly value is a view).

use lilac_ast::Type as AstType;
use lilac_error::{codes, Diagnostic, ErrorGuaranteed};
use lilac_hir::{HirExpr, HirExprKind};
use lilac_span::Span;
use lilac_ty::{TypeKind, TypeRef};

use crate::body::FnCx;
use crate::Checker;

/// Whether `place` is reached through a readonly reference: it is read
/// through one, or is a field of a place that is. A readonly local itself
/// is not: rebinding it to another reference changes nothing it reaches.
pub(crate) fn is_readonly_place(place: &HirExpr) -> bool {
    match &place.kind {
        HirExprKind::Field { base, .. }
        | HirExprKind::Assumed {
            base: Some(base), ..
        } => is_readonly_place(base),
        HirExprKind::Deref(inner) => inner.ty.is_readonly || is_readonly_place(inner),
        _ => false,
    }
}

/// Whether a `ref` of `value`, a value or a place, is readonly: it is one
/// already, or is reached through one.
pub(crate) fn is_readonly_value(value: &HirExpr) -> bool {
    value.ty.is_readonly || is_readonly_place(value)
}

/// The local at the bottom of `place`'s chain of fields and dereferences.
fn root_local(place: &HirExpr) -> Option<lilac_hir::LocalId> {
    match &place.kind {
        HirExprKind::Local(id) => Some(*id),
        HirExprKind::Field { base, .. }
        | HirExprKind::Deref(base)
        | HirExprKind::Move(base)
        | HirExprKind::RefOf(base)
        | HirExprKind::Assumed {
            base: Some(base), ..
        } => root_local(base),
        _ => None,
    }
}

impl Checker<'_> {
    /// A parameter's type syntax: `readonly T` is allowed here.
    pub(crate) fn resolve_param_syntax(&mut self, ty: &AstType) -> TypeRef {
        if !ty.is_readonly {
            return self.resolve_syntax(ty);
        }
        let resolved = self.resolve_shape(ty);
        if resolved.is_error() {
            return resolved;
        }
        if self.types.is_opaque_ref(resolved) {
            let shown = self.show(resolved.writable());
            self.diags.emit(
                Diagnostic::error(codes::E082, format!("`{shown}` cannot be readonly"))
                    .label(ty.span, true, "`readonly` takes a value type")
                    .help(format!(
                        "`{shown}` has nothing to read through it: write `{shown}`"
                    )),
            );
            return resolved.writable();
        }
        resolved.with_readonly(true)
    }

    /// `E082` for `readonly` written outside a parameter's type, at `ty`:
    /// the type recovers as the `ref` it also is.
    pub(crate) fn readonly_outside_param(&mut self, ty: &AstType) {
        let keyword = Span::new(ty.span.lo.0, ty.span.lo.0 + 8, ty.span.file);
        self.diags.emit(
            Diagnostic::error(
                codes::E082,
                "`readonly` is written only on a parameter's type",
            )
            .label(keyword, true, "not a parameter")
            .help("a local, field or out holds a plain `ref`: write `ref` here"),
        );
    }

    /// `value` passed to the readonly slot `want`: a reference of its type
    /// passes as it is (keeping whether it is readonly); anything else is
    /// converted to the value type and borrowed: a place where it is, any
    /// other value as a statement temporary.
    pub(crate) fn readonly_arg(
        &mut self,
        value: HirExpr,
        want: TypeRef,
        want_span: Span,
    ) -> HirExpr {
        if value.ty.is_error() {
            return value;
        }
        if value.ty.is_ref && value.ty.id == want.id {
            return value;
        }
        let value = self.coerce(value, TypeRef::value(want.id), want_span);
        if value.ty.is_error() {
            return value;
        }
        borrow(value)
    }

    /// Whether the function type `found` is the `stated` one but for
    /// parameters it reads (`readonly T` where `ref T` is stated), which
    /// take whatever the stated ones take.
    pub(crate) fn function_fits(&self, found: TypeRef, stated: TypeRef) -> bool {
        if found.is_ref != stated.is_ref {
            return false;
        }
        match (self.types.kind(found.id), self.types.kind(stated.id)) {
            (
                TypeKind::Func {
                    params,
                    returns,
                    failures,
                    c_abi,
                },
                TypeKind::Func {
                    params: stated_params,
                    returns: stated_returns,
                    failures: stated_failures,
                    c_abi: stated_c_abi,
                },
            ) => {
                slots_fit(params, stated_params)
                    && returns == stated_returns
                    && failures == stated_failures
                    && c_abi == stated_c_abi
            }
            _ => false,
        }
    }

    /// `E082` for the readonly `value` passed where `ref` may change it
    /// (`want_span`).
    pub(crate) fn readonly_as_ref(
        &mut self,
        fcx: Option<&FnCx>,
        value: &HirExpr,
        want_span: Span,
    ) -> ErrorGuaranteed {
        let diagnostic =
            Diagnostic::error(codes::E082, "a readonly value cannot be passed as `ref`")
                .label(value.span, true, "this is readonly")
                .label(want_span, false, "a `ref` may change what it is given");
        let diagnostic = self.readonly_origin(fcx, value, diagnostic);
        let diagnostic = if fcx.is_some() {
            diagnostic
                .help("if the function called only reads it, declare its parameter `readonly`")
        } else {
            diagnostic
        };
        self.diags.emit(diagnostic)
    }

    /// `E082` for the bare-`self` method `method` of `owner` called on the
    /// readonly `receiver`.
    pub(crate) fn readonly_receiver(
        &mut self,
        fcx: &FnCx,
        receiver: &HirExpr,
        method: &str,
        owner: &str,
        member_span: Span,
    ) -> ErrorGuaranteed {
        let diagnostic = Diagnostic::error(
            codes::E082,
            format!("`{method}` may change its receiver, which is readonly here"),
        )
        .label(member_span, true, "takes `self`, a `ref`")
        .label(receiver.span, false, "readonly");
        let diagnostic = self
            .readonly_origin(Some(fcx), receiver, diagnostic)
            .help(format!(
                "if `{method}` only reads it, declare `self: readonly {owner}`"
            ));
        self.diags.emit(diagnostic)
    }

    /// `E082` for the readonly `operand` given to `hook` at `span`, which
    /// takes it as `ref`; `noun` names what the operand is to the hook
    /// (an operator's "operand", a format hole's "value").
    pub(crate) fn readonly_operand(
        &mut self,
        operand: &HirExpr,
        hook: &str,
        noun: &str,
        span: Span,
    ) -> ErrorGuaranteed {
        let diagnostic = Diagnostic::error(
            codes::E082,
            format!("`{hook}` takes this {noun} as `ref`, which may change it"),
        )
        .label(operand.span, true, "this is readonly");
        let diagnostic = if span == operand.span {
            diagnostic
        } else {
            diagnostic.label(span, false, format!("calls `{hook}`"))
        };
        self.diags.emit(diagnostic.help(format!(
            "if `{hook}` only reads it, declare its {noun} `readonly`"
        )))
    }

    /// `E082` for an assignment to `place`, reached through a readonly
    /// reference.
    pub(crate) fn readonly_assign(&mut self, fcx: &FnCx, place: &HirExpr) -> ErrorGuaranteed {
        let diagnostic = Diagnostic::error(codes::E082, "cannot change a readonly value").label(
            place.span,
            true,
            "reached through a readonly reference",
        );
        let diagnostic = self.readonly_origin(Some(fcx), place, diagnostic);
        self.diags.emit(diagnostic)
    }

    /// `E082` for the intrinsic `name`, which writes through its readonly
    /// `pointer`.
    pub(crate) fn readonly_write(
        &mut self,
        fcx: &FnCx,
        pointer: &HirExpr,
        name: &str,
    ) -> ErrorGuaranteed {
        let diagnostic = Diagnostic::error(
            codes::E082,
            format!("`{name}` changes what its `ref` points to, which is readonly here"),
        )
        .label(pointer.span, true, "this is readonly");
        let diagnostic = self.readonly_origin(Some(fcx), pointer, diagnostic);
        self.diags.emit(diagnostic)
    }

    /// Names the readonly parameter or local `value` is reached through,
    /// when one is.
    fn readonly_origin(
        &self,
        fcx: Option<&FnCx>,
        value: &HirExpr,
        diagnostic: Diagnostic,
    ) -> Diagnostic {
        let Some((fcx, local)) = fcx.zip(root_local(value)) else {
            return diagnostic;
        };
        let local_info = &fcx.locals[local.0 as usize];
        if !local_info.ty.is_readonly || local_info.name.is_empty() {
            return diagnostic;
        }
        let name = &local_info.name;
        if !fcx.params.contains(&local) {
            let text = format!("`{name}` holds a readonly reference");
            return diagnostic.label(fcx.decl_span(local), false, text);
        }
        let change = if name == "self" {
            "to change it, take a bare `self`".to_string()
        } else {
            let ty = self.show(local_info.ty.writable());
            format!("to change it, declare `{name}: {ty}`")
        };
        diagnostic
            .label(
                fcx.decl_span(local),
                false,
                format!("`{name}` is declared `readonly` here"),
            )
            .help(change)
    }
}

/// A `ref` of `value` for a readonly slot: the place itself, or a
/// statement temporary of any other value.
pub(crate) fn borrow(value: HirExpr) -> HirExpr {
    let readonly = is_readonly_place(&value);
    HirExpr {
        ty: TypeRef::reference_of(value.ty.id, readonly),
        span: value.span,
        kind: HirExprKind::RefOf(Box::new(value)),
    }
}

/// Whether a function's parameters `found` are the `stated` ones, a
/// `readonly T` standing for a stated `ref T`: it takes whatever a `ref`
/// does, so a use checked against the stated slot is a valid call.
pub(crate) fn slots_fit(found: &[TypeRef], stated: &[TypeRef]) -> bool {
    found.len() == stated.len()
        && found.iter().zip(stated).all(|(found, stated)| {
            found == stated
                || (found.is_readonly
                    && stated.is_ref
                    && !stated.is_readonly
                    && found.id == stated.id)
        })
}
