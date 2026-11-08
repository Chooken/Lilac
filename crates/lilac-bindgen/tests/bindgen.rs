//! The fixtures under `tests/fixtures` and the libraries under
//! `libraries/` (SDL, its add-ons in `libraries/SDL/*`, and Slang): each is a `bindings.toml`, the headers it reads and
//! the bindings `lilac-bindgen` wrote for them, checked in. The bindings
//! must be what the generator writes now (`--check`), and each one's
//! `layout_test.c` must compile for every target it names, over the stub C
//! headers the generator reads them with, so C agrees with the sizes,
//! alignments and offsets the bindings were made from. `crates/lilac-cli/tests/bindgen.rs` checks
//! the Lilac side: the bindings check on each target and the layout tests
//! pass on the host.
//!
//! Both need libclang (and the second `clang`): `LIBCLANG_PATH`, else the
//! LLVM tree in `LLVM_SYS_181_PREFIX`. Without them the tests are skipped.
//! After changing the generator, regenerate a fixture with `cargo run -p
//! lilac-bindgen -- crates/lilac-bindgen/tests/fixtures/<name>` (and
//! `libraries/<name>`, `libraries/SDL/<add-on>`) and review the difference.

use std::path::{Path, PathBuf};
use std::process::Command;

use lilac_bindgen::{c_test_file, write_stub_headers, Config, Language, CONFIG_FILE};

/// Every fixture folder, then every library with bindings, and the
/// bindings inside a library (SDL's add-ons).
fn fixtures() -> Vec<PathBuf> {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut dirs = Vec::new();
    for root in [
        crate_dir.join("tests/fixtures"),
        crate_dir.join("../../libraries"),
    ] {
        dirs.extend(with_bindings(&root, 2));
    }
    dirs
}

/// The folders below `root`, `depth` levels down at most, holding a
/// `bindings.toml`, in order.
fn with_bindings(root: &Path, depth: usize) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(root)
        .unwrap_or_else(|_| panic!("reads `{}`", root.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort();
    let mut dirs = Vec::new();
    for dir in found {
        if dir.join(CONFIG_FILE).is_file() {
            dirs.push(dir.clone());
        }
        if depth > 1 {
            dirs.extend(with_bindings(&dir, depth - 1));
        }
    }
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
    let stubs = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bindgen-stubs");
    write_stub_headers(&stubs).expect("writes the stub headers");
    for fixture in fixtures() {
        let config = Config::read(&fixture.join(CONFIG_FILE))
            .unwrap_or_else(|_| panic!("{} has a valid {CONFIG_FILE}", fixture.display()));
        let Some(tests) = &config.tests else { continue };
        let source = tests.join(c_test_file(config.language));
        for target in &config.targets {
            let triple = target.to_triple();
            let mut command = Command::new(&clang);
            let language: &[&str] = match config.language {
                Language::C => &["-xc"],
                Language::Cpp => &["-xc++", "-std=c++17"],
            };
            command
                .args(language)
                .args(["-fsyntax-only", "-ffreestanding", "-Werror", "-nostdinc"])
                .arg("-isystem")
                .arg(&stubs)
                .arg(format!("--target={triple}"))
                .args(&config.clang_args);
            for dir in config.search_dirs() {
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
