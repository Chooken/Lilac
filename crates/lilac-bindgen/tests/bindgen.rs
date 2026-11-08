//! The fixtures under `tests/fixtures`: each is a `bindings.toml`, the
//! headers it reads and the bindings `lilac-bindgen` wrote for them,
//! checked in. The bindings must be what the generator writes now
//! (`--check`), and each fixture's `layout_test.c` must compile for every
//! target it names, so C agrees with the sizes, alignments and offsets
//! the bindings were made from. `crates/lilac-cli/tests/bindgen.rs` checks
//! the Lilac side: the bindings check on each target and the layout tests
//! pass on the host.
//!
//! Both need libclang (and the second `clang`): `LIBCLANG_PATH`, else the
//! LLVM tree in `LLVM_SYS_181_PREFIX`. Without them the tests are skipped.
//! After changing the generator, regenerate a fixture with `cargo run -p
//! lilac-bindgen -- crates/lilac-bindgen/tests/fixtures/<name>` and review
//! the difference.

use std::path::{Path, PathBuf};
use std::process::Command;

use lilac_bindgen::{Config, CONFIG_FILE, C_TEST_FILE};

/// Every fixture folder.
fn fixtures() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)
        .expect("reads the fixtures folder")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join(CONFIG_FILE).is_file())
        .collect();
    dirs.sort();
    dirs
}

/// The folder holding libclang: `LIBCLANG_PATH`, else the LLVM tree's
/// `bin` (Windows) or `lib`. `None` when there is none.
fn libclang_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LIBCLANG_PATH") {
        return Some(PathBuf::from(dir));
    }
    let prefix = PathBuf::from(std::env::var_os("LLVM_SYS_181_PREFIX")?);
    let (dir, names): (&str, &[&str]) = if cfg!(windows) {
        ("bin", &["libclang.dll"])
    } else if cfg!(target_os = "macos") {
        ("lib", &["libclang.dylib"])
    } else {
        ("lib", &["libclang.so"])
    };
    let dir = prefix.join(dir);
    names
        .iter()
        .any(|name| dir.join(name).is_file())
        .then_some(dir)
}

/// The toolchain `clang`: the LLVM tree's, else `clang` on `PATH`.
fn clang() -> Option<PathBuf> {
    if let Some(prefix) = std::env::var_os("LLVM_SYS_181_PREFIX") {
        let path = Path::new(&prefix)
            .join("bin")
            .join(format!("clang{}", std::env::consts::EXE_SUFFIX));
        if path.is_file() {
            return Some(path);
        }
    }
    let path = PathBuf::from("clang");
    let runs = Command::new(&path)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success());
    runs.then_some(path)
}

#[test]
fn fixtures_are_what_the_generator_writes() {
    let Some(libclang) = libclang_dir() else {
        eprintln!("skipping: no libclang (set LIBCLANG_PATH or LLVM_SYS_181_PREFIX)");
        return;
    };
    for fixture in fixtures() {
        let out = Command::new(env!("CARGO_BIN_EXE_lilac-bindgen"))
            .arg(&fixture)
            .arg("--check")
            .env("LIBCLANG_PATH", &libclang)
            .output()
            .expect("runs lilac-bindgen");
        assert!(
            out.status.success(),
            "{} is out of date; regenerate it with `cargo run -p lilac-bindgen -- {}` and \
             review the difference:\n{}{}",
            fixture.display(),
            fixture.display(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn c_layout_tests_compile_for_every_target() {
    let Some(clang) = clang() else {
        eprintln!("skipping: no clang (set LLVM_SYS_181_PREFIX)");
        return;
    };
    for fixture in fixtures() {
        let config = Config::read(&fixture.join(CONFIG_FILE))
            .unwrap_or_else(|_| panic!("{} has a valid {CONFIG_FILE}", fixture.display()));
        let Some(tests) = &config.tests else { continue };
        let source = tests.join(C_TEST_FILE);
        for target in &config.targets {
            let triple = target.to_triple();
            let mut command = Command::new(&clang);
            command
                .args(["-fsyntax-only", "-ffreestanding", "-Werror"])
                .arg(format!("--target={triple}"))
                .args(&config.clang_args);
            for dir in &config.include {
                command.arg("-I").arg(dir);
            }
            let out = command.arg(&source).output().expect("runs clang");
            assert!(
                out.status.success(),
                "{} fails on {triple}:\n{}",
                source.display(),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}
