//! The layout tests: `layout_test.c`, a `_Static_assert` per size,
//! alignment and field offset that C checks against the real headers, and
//! `layout_test.lilac`, a `test` per type that Lilac checks against what
//! the bindings declare. Both are written per target and merged.

use lilac_target::Target;

use crate::extract::{include_lines, Layout};
use crate::merge::{merge, Syntax, Unit};
use crate::HEADER_LINE;

/// `layout_test.c` for `targets`, each target's layouts in order.
pub fn c_test(targets: &[Target], layouts: &[Vec<Layout>], headers: &[String]) -> String {
    let per_target: Vec<Vec<Unit>> = layouts
        .iter()
        .map(|layouts| {
            layouts
                .iter()
                .filter_map(|layout| {
                    let c_type = layout.c_type.as_deref()?;
                    Some(Unit {
                        key: layout.lilac.clone(),
                        text: c_asserts(layout, c_type),
                    })
                })
                .collect()
        })
        .collect();
    let mut out = format!("/* {} */\n\n", HEADER_LINE.trim_start_matches("// "));
    out.push_str(&include_lines(headers));
    out.push('\n');
    out.push_str(&merge(targets, &per_target, Syntax::C));
    out.push('\n');
    out
}

/// One type's asserts.
fn c_asserts(layout: &Layout, c_type: &str) -> String {
    let name = &layout.lilac;
    let mut lines = vec![
        format!(
            "_Static_assert(sizeof({c_type}) == {}, \"{name} size\");",
            layout.size
        ),
        format!(
            "_Static_assert(_Alignof({c_type}) == {}, \"{name} alignment\");",
            layout.align
        ),
    ];
    for (field, offset) in &layout.fields {
        lines.push(format!(
            "_Static_assert(__builtin_offsetof({c_type}, {field}) == {offset}, \"{name}.{field} offset\");"
        ));
    }
    lines.join("\n")
}

/// `layout_test.lilac` for `targets`: the types named through the
/// namespace the bindings are mounted as.
pub fn lilac_test(targets: &[Target], layouts: &[Vec<Layout>], namespace: &str) -> String {
    let per_target: Vec<Vec<Unit>> = layouts
        .iter()
        .map(|layouts| {
            layouts
                .iter()
                .map(|layout| Unit {
                    key: layout.lilac.clone(),
                    text: lilac_layout_test(layout, namespace),
                })
                .collect()
        })
        .collect();
    let mut out = format!("{HEADER_LINE}\n\nusing Standard\nusing Standard.Testing\n\n");
    out.push_str(&merge(targets, &per_target, Syntax::Lilac));
    out.push('\n');
    out
}

/// One type's test.
fn lilac_layout_test(layout: &Layout, namespace: &str) -> String {
    let path = format!("{namespace}.{}", layout.lilac);
    format!(
        "test \"{} layout\" {{\n    expect_equal[Int](@size_of({path}), {})\n    expect_equal[Int](@align_of({path}), {})\n}}",
        layout.lilac, layout.size, layout.align
    )
}

#[cfg(test)]
mod tests {
    use super::{c_asserts, lilac_layout_test};
    use crate::extract::Layout;

    #[test]
    fn asserts_cover_every_field() {
        let layout = Layout {
            lilac: "Point".to_owned(),
            c_type: Some("struct Point".to_owned()),
            size: 8,
            align: 4,
            fields: vec![("x".to_owned(), 0), ("y".to_owned(), 4)],
        };
        assert_eq!(
            c_asserts(&layout, "struct Point"),
            "_Static_assert(sizeof(struct Point) == 8, \"Point size\");\n\
             _Static_assert(_Alignof(struct Point) == 4, \"Point alignment\");\n\
             _Static_assert(__builtin_offsetof(struct Point, x) == 0, \"Point.x offset\");\n\
             _Static_assert(__builtin_offsetof(struct Point, y) == 4, \"Point.y offset\");"
        );
        assert_eq!(
            lilac_layout_test(&layout, "Lib.C"),
            "test \"Point layout\" {\n    expect_equal[Int](@size_of(Lib.C.Point), 8)\n    \
             expect_equal[Int](@align_of(Lib.C.Point), 4)\n}"
        );
    }
}
