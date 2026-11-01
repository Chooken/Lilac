//! `Standard.Terminal` links on every native target: the terminal size
//! (`GetConsoleScreenBufferInfo` from `kernel32.lib`, the `TIOCGWINSZ`
//! `ioctl` on Linux, `ioctl` from `libSystem` on macOS), virtual terminal
//! processing (`SetConsoleMode`), the styles, the cursor and screen
//! control, raw mode and its keys (`PeekConsoleInputW`,
//! `ReadConsoleInputW`, `tcgetattr`, `tcsetattr`, `poll`, Linux's
//! `ppoll`), display widths (`width`, `pad`, `truncate`, over the
//! generated width table), the canvas (`Canvas`, its pixels and its
//! frame pacing over `Os.sleep`), and the exit hook that restores the
//! terminal. A missing stub or a wrong declaration shows up as a failed
//! link.
//!
//! The program is built for each native target at `debug` and
//! `release`, cross-linked with the development sysroot's `lld`;
//! `tests/standard/src/Terminal` runs the same code on the host.

mod support;

use std::path::Path;
use std::process::Command;

/// The native targets: every `Target::link_info` pair.
const TARGETS: [&str; 6] = [
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
];

const PROGRAM: &str = "using Standard
using Standard.Io
using Standard.Os as Os
using Standard.Terminal

main: function () nothing {
    columns: Int = 80
    if size() -> found: TerminalSize {
        columns = found.columns
    }
    if Os.terminal_size(Os.standard_error()).get() -> raw: Os.TerminalSize {
        columns += raw.columns as Uint16 as Int
    }
    if Os.enable_virtual_terminal(Os.standard_output()).get() -> _mode: @bit32 {
        columns += 1
    }
    set_colors(.Error, .Palette)
    enter_alternate_screen()
    hide_cursor()
    clear_screen()
    move_to(2, 3)
    print($\"{Cursor.up(1)}{Cursor.SAVE}{Line.CLEAR}{red(\"columns\")} {Style.new().rgb(1, 2, 3).on(.Palette(9)).bold().paint($\"{columns}\")}\")
    print_error_line($\"{bright_cyan(\"error\")}\")
    print_line($\"{pad(\"a\", width(\"日本\"))}{truncate(red(\"long text\"), 5)}\")
    flush()
    show_cursor()
    leave_alternate_screen()
    if RawMode.enter() -> raw: RawMode {
        if raw.read_key_timeout(10) -> key: Optional[KeyEvent] {
            if key.get() -> pressed: KeyEvent {
                print_line($\"{pressed}\")
            }
        }
        if raw.read_event_timeout(10) -> event: Optional[Event] {
            if event.get() -> seen: Event {
                print_line($\"{seen}\")
            }
        }
        if raw.read_event() -> seen: Event {
            print_line($\"{seen}\")
        }
        if raw.read_key() -> pressed: KeyEvent {
            print_line($\"{pressed}\")
        }
    }
    if Canvas.open() -> canvas: Canvas {
        canvas.set_style(Style.new().green())
        canvas.write(1, 1, \"hello\")
        canvas.fill(0, 2, 4, 1, \"#\")
        canvas.box(0, 0, canvas.get_width(), canvas.get_height())
        canvas.set_pixel(0, 6, .Red)
        if canvas.get_pixel(0, 6) == .Red and canvas.get(1, 1).continued {
            canvas.reset_style()
        }
        canvas.show()
        canvas.next_frame(30)
        if canvas.key() -> pressed: KeyEvent {
            print_line($\"{pressed}\")
        }
        canvas.set_interrupt_is_key(true)
        print_line($\"{canvas.wait_key()}\")
    }
    sleep(1)
    restore()
}
";

#[test]
fn terminal_links_natively() {
    let Some(sysroot) = support::sysroot() else {
        eprintln!("skipping: no lld");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lilac-terminal-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("creates scratch dir");
    std::fs::write(dir.join("terminal.lilac"), PROGRAM).expect("writes the program");
    let standard = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lib/Standard");
    let builds: Vec<(&str, &str)> = TARGETS
        .iter()
        .flat_map(|triple| ["debug", "release"].map(|mode| (*triple, mode)))
        .collect();
    let failures: Vec<String> = support::parallel(&builds, |(triple, mode)| {
        let out = Command::new(env!("CARGO_BIN_EXE_lilac"))
            .args(["build", "-q"])
            .arg(format!("--lib=Standard={}", standard.display()))
            .arg(format!("--target={triple}"))
            .arg(format!("--mode={mode}"))
            .arg(format!(
                "--build-dir={}",
                dir.join(format!("build-{triple}-{mode}")).display()
            ))
            .arg("-o")
            .arg(dir.join(format!("{triple}-{mode}")))
            .arg("terminal.lilac")
            .current_dir(&dir)
            .env("LILAC_SYSROOT", &sysroot)
            .env("NO_COLOR", "1")
            .output()
            .expect("runs lilac");
        (!out.status.success()).then(|| {
            format!(
                "{triple} ({mode}):\n{}",
                String::from_utf8_lossy(&out.stderr)
            )
        })
    })
    .into_iter()
    .flatten()
    .collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
