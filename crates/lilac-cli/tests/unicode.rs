//! Grapheme segmentation (string plan phase 3) against Unicode's own
//! conformance file, `tools/unicode/ucd/GraphemeBreakTest.txt`.
//!
//! Each row of the file is a run of scalars with `÷` (a boundary) or `×`
//! (none) between them. This test packs every row into one byte string:
//! each scalar's UTF-8, then `FF` for a boundary after it or `FE` for
//! none (the last scalar takes no mark: the end is a boundary), and `C0`
//! ending the row; none of the three bytes occurs in UTF-8. The program
//! builds each row's string and checks its boundaries four ways: the
//! character view forward and backward, `index_after` and `index_before`,
//! and `get_count`. It prints a line per failing row and runs in Debug
//! and in Release.
//!
//! Update the data with the Unicode release's files (`tools/unicode/ucd`),
//! then rerun `tools/unicode/gen_tables.py`.

mod support;

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

const TEST_DATA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tools/unicode/ucd/GraphemeBreakTest.txt"
));

/// Every row as bytes (see the module comment) and the row count.
fn packed_rows() -> (Vec<u8>, usize) {
    let mut bytes = Vec::new();
    let mut rows = 0;
    for line in TEST_DATA.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(
            parts.first(),
            Some(&"÷"),
            "a row starts with a boundary: {line}"
        );
        assert_eq!(
            parts.last(),
            Some(&"÷"),
            "a row ends with a boundary: {line}"
        );
        let inner = &parts[1..parts.len() - 1];
        for (index, part) in inner.iter().enumerate() {
            if index % 2 == 0 {
                let value = u32::from_str_radix(part, 16).expect("a code point");
                let scalar = char::from_u32(value).expect("the file holds scalars only");
                let mut utf8 = [0; 4];
                bytes.extend_from_slice(scalar.encode_utf8(&mut utf8).as_bytes());
            } else {
                bytes.push(match *part {
                    "÷" => 0xFF,
                    "×" => 0xFE,
                    other => panic!("unknown mark {other}"),
                });
            }
        }
        bytes.push(0xC0);
        rows += 1;
    }
    (bytes, rows)
}

fn program() -> (String, usize) {
    let (bytes, rows) = packed_rows();
    assert!(rows > 500, "only {rows} rows");
    let mut literal = String::new();
    for byte in bytes {
        let _ = write!(literal, "\\x{byte:02X}");
    }
    let source = format!(
        r#"using Standard
using Standard.Collections
using Standard.Io

DATA: @byte_buffer => "{literal}"

main: function () nothing {{
    data: UnsafeSlice[Byte] = DATA
    at: Int = 0
    row: Int = 0
    failed: Int = 0
    loop if at < data.get_count() {{
        text: String = String.new("")
        // The boundaries' byte offsets, the start and the end included.
        expected: List[Int] = List[Int].new()
        expected.add(0)
        start: Int = at
        loop if data.get(at) != 0xC0 as Byte {{
            byte: Byte = data.get(at)
            if byte == 0xFF as Byte or byte == 0xFE as Byte {{
                text.add_bytes_lossy(data.slice(Range.of(start, at)))
                if byte == 0xFF as Byte {{
                    expected.add(text.bytes().get_count())
                }}
                start = at + 1
            }}
            at += 1
        }}
        text.add_bytes_lossy(data.slice(Range.of(start, at)))
        expected.add(text.bytes().get_count())
        at += 1
        if not check(ref text, ref expected) {{
            print_line($"FAIL row {{row + 1}}")
            failed += 1
        }}
        row += 1
    }}
    print_line($"checked {{row}} rows, {{failed}} failed")
}}

/// Whether every way of segmenting `text` finds the `expected` offsets.
check: function (text: ref String, expected: ref List[Int]) ok: Bool {{
    ok = text.get_count() == expected.get_count() - 1
    // The character view, forward.
    offset: Int = 0
    index: Int = 1
    forward: StringCharacterView = text.characters()
    loop if forward.next() -> character: Character {{
        offset += character.bytes().get_count()
        if index >= expected.get_count() or expected.get(index) != offset {{
            ok = false
        }}
        index += 1
    }}
    ok = ok and index == expected.get_count()
    // The character view, backward.
    offset = text.bytes().get_count()
    index = expected.get_count() - 2
    backward: StringCharacterView = text.characters()
    loop if backward.next_back() -> character: Character {{
        offset -= character.bytes().get_count()
        if index < 0 or expected.get(index) != offset {{
            ok = false
        }}
        index -= 1
    }}
    ok = ok and index == -1 as Int
    // index_after and index_before.
    position: StringIndex = text.start_index()
    index = 1
    loop if position != text.end_index() and index < expected.get_count() {{
        next: StringIndex = text.index_after(position)
        if next.get_offset() != expected.get(index) or text.index_before(next) != position {{
            ok = false
        }}
        position = next
        index += 1
    }}
    ok = ok and position == text.end_index() and index == expected.get_count()
}}
"#
    );
    (source, rows)
}

#[test]
fn graphemes_match_the_unicode_conformance_file() {
    let Some(sysroot) = support::sysroot() else {
        eprintln!("skipping: no lld");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lilac-unicode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("creates scratch dir");
    let (source, rows) = program();
    std::fs::write(dir.join("graphemes.lilac"), &source).expect("writes the program");
    let standard = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lib/Standard");
    let failures = support::parallel(&["debug", "release"], |mode| {
        let exe = dir.join(format!("graphemes-{mode}{}", std::env::consts::EXE_SUFFIX));
        let build = Command::new(env!("CARGO_BIN_EXE_lilac"))
            .args(["build", "-q"])
            .arg(format!("--lib=Standard={}", standard.display()))
            .arg(format!("--mode={mode}"))
            .arg(format!(
                "--build-dir={}",
                dir.join(format!("build-{mode}")).display()
            ))
            .arg("-o")
            .arg(&exe)
            .arg("graphemes.lilac")
            .current_dir(&dir)
            .env("LILAC_SYSROOT", &sysroot)
            .env("NO_COLOR", "1")
            .output()
            .expect("runs lilac");
        assert!(
            build.status.success(),
            "{mode} build failed:\n{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = Command::new(&exe).output().expect("runs the program");
        let output = String::from_utf8_lossy(&run.stdout).into_owned();
        let mut failures: Vec<String> = output
            .lines()
            .filter(|line| line.starts_with("FAIL"))
            .map(|line| format!("{mode}: {line}"))
            .collect();
        if !output.contains(&format!("checked {rows} rows")) || !run.status.success() {
            failures.push(format!(
                "{mode}: did not finish ({:?}):\n{output}{}",
                run.status,
                String::from_utf8_lossy(&run.stderr)
            ));
        }
        failures
    })
    .concat();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
