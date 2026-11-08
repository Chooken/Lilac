//! The bindings `lilac-bindgen` generated for its fixtures
//! (`crates/lilac-bindgen/tests/fixtures`) are Lilac that checks on every
//! target the fixture names, and each fixture's layout tests pass on the
//! host: the sizes and alignments Lilac gives the bound structures are the
//! ones C gave them. `crates/lilac-bindgen/tests/bindgen.rs` checks the
//! generator writes those files and that C agrees with them.

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;

/// Each fixture's layout-test project and the targets its
/// `bindings.toml` names.
const FIXTURES: &[(&str, &[&str])] = &[(
    "basic/project",
    &[
        "x86_64-pc-windows-msvc",
        "x86_64-unknown-linux-gnu",
        "aarch64-apple-darwin",
    ],
)];

fn fixture(project: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../lilac-bindgen/tests/fixtures")
        .join(project)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

#[test]
fn bindings_check_on_every_target() {
    for (project, targets) in FIXTURES {
        let dir = fixture(project);
        for target in *targets {
            let out = Command::new(env!("CARGO_BIN_EXE_lilac"))
                .current_dir(&dir)
                .args(["check", "-q", "."])
                .arg(format!("--target={target}"))
                .output()
                .expect("runs lilac check");
            assert!(
                out.status.success(),
                "`lilac check --target={target}` fails on {project}:\n{}",
                text(&out.stderr)
            );
        }
    }
}

#[test]
fn layout_tests_pass_on_the_host() {
    let Some(clang) = support::clang() else {
        eprintln!("skipping: no clang (set LLVM_SYS_181_PREFIX)");
        return;
    };
    let sysroot = if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
        let Some(sysroot) = support::sysroot() else {
            eprintln!("skipping: no lld in LLVM_SYS_181_PREFIX");
            return;
        };
        Some(sysroot)
    } else {
        None
    };
    for (project, _) in FIXTURES {
        let build = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("bindgen")
            .join(project);
        let mut command = Command::new(env!("CARGO_BIN_EXE_lilac"));
        command
            .current_dir(fixture(project))
            .args(["test", "-q", "."])
            .arg(format!("--build-dir={}", build.display()))
            .env("LILAC_LINKER", &clang);
        match &sysroot {
            Some(sysroot) => command.env("LILAC_SYSROOT", sysroot),
            None => command.arg("--libc"),
        };
        let out = command.output().expect("runs lilac test");
        let stdout = text(&out.stdout);
        assert!(
            out.status.success(),
            "`lilac test` fails on {project}:\n{stdout}{}",
            text(&out.stderr)
        );
        assert!(stdout.contains("test result: ok."), "{stdout}");
    }
}
