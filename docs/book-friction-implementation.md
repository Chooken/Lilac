# Book friction: implementation plan

> Status: proposed, 2026-11-02. How to carry out
> `docs/book-friction-plan.md`. The items the review commented on are
> built as decided there; the items it did not comment on are taken as
> approved as proposed (strike any that are not). Declined items (the
> `for` loop, dangling-`ref` checks, literal default types, `return`
> with a value) are not here.
>
> Every step below is one commit that passes the gates (`cargo fmt
> --check`, clippy, `cargo test --workspace`), updates the book
> listings that worked around the item, and marks the item done in the
> friction plan. Numbers in brackets are the friction plan's item
> numbers. Sizes: **S** an afternoon, **M** a day or two, **L** most
> of a week.

## Step 0: keep the book honest (S)

Before changing anything the book shows, make the book a test, so each
later step proves its chapter still builds and the old workaround can be
deleted with confidence.

- `crates/lilac-cli/tests/book.rs`: read every `docs/book/*.md`, take
  each ` ```lilac ` block that declares `main:`, build it with the run
  tests' harness (`support::build_and_run`, Standard mounted), and run
  it with empty standard input.
- Fence tags say what to expect: ` ```lilac ` must build and exit 0;
  ` ```lilac,fails ` must fail to compile (the chapter shows the error);
  ` ```lilac,panics ` must exit 101; ` ```lilac,ignore ` is skipped
  (the C example, multi-file projects). When the block is followed by a
  ` ```text ` block whose first line is not a `$` command, compare it
  with standard output.
- Tag the existing listings (the scratch checker's skip list becomes
  `ignore` tags: `using Garden`, `using Geometry`, `using Search`,
  `extern function`). Programs that read input (the guessing game) get
  `ignore` or a `<!-- stdin: ... -->` comment the test reads.

## Milestone 1: library fixes (no compiler change)

### 1.1 Cleanups (S) [7, 9, 10, 13, 23, 27]

- `Collections/map.lilac`: `MAX_OCCUPENCY` → `MAX_OCCUPANCY`,
  `get_occupency` → `get_occupancy`, the "Dictionary's can only
  reserve" message.
- `examples/terminal/canvas/src/main.lilac:61-62`: `-self.dx`,
  `-self.dy`.
- `Debug/assert.lilac`: `assert(condition: Bool, message: Format)`,
  under `if @builtin.Build.mode == .Debug`; update its callers
  (`grep -rn "Debug.assert\|assert(" lib tests`).
- Renames: `Optional.unwrap_or_panic` → `get_or_panic` (and the
  `function(self` spacing), add `Optional.get_or(default)`,
  `Result.is_error`, `Result.get_error`. `List.pop` becomes a failing
  call (`value: T else nothing`); nothing in `lib` calls it, so only
  tests and the book change.
- `String.repeating` → `String.repeat`.
- E022's "struct literal" → "structure literal"; grep the diagnostics
  for leftover `struct`/`object`/`enum` wording
  (`grep -rn '"[^"]*\bstruct literal' crates`).

### 1.2 Mixed `==` hooks (S) [1]

- `scripts/numeric_types.pl`: beside the mixed arithmetic hooks, emit
  `@eql: function (lhs: T, rhs: @bitN) Bool` and the mirrored
  `(lhs: @bitN, rhs: T)` for every integer and float type, then rerun
  the script.
- Remove the `== 0 as Int` style from `lib`, `tests` and the book
  (`grep -rn " as Int\b" lib tests docs/book`, keeping real
  conversions).
- Test: `tests/language` program comparing each width with a literal
  both ways, and `!=`.

### 1.3 Template usings (S) [16]

- `templates/project/lilac.toml`: `usings = ["Standard",
  "Standard.Io", "Standard.Collections"]` with its comment;
  `settings_tests::the_template_*` if they pin `[]`.
- Book: chapter 1's `main.lilac` loses its `using`s; chapter 7
  explains the manifest line.

### 1.4 Small library additions (M) [3, 5, 17, 24, 29, 30]

- [3] Numeric `parse` takes `text: Format` through `gathered.lilac`
  (`numeric_types.pl`, `float_format.lilac`); the byte form stays as
  `parse_bytes`. Book ch. 2 and 9 lose `.bytes().unsafe_slice()`.
- [5] `Process.exit(code: Int32)` (`Process/process.lilac`), converting
  to `@bit32` inside. `never` comes with step 4.3.
- [17] `Box.value: function (self) ref T` and `set`. Book ch. 15's
  linked list sums by reference.
- [24] `character.lilac`: `@conversion: function (from: Scalar)
  Character`.
- [29] `List`: `clear`, `reverse`, `first`, `last` (failing like
  `get`), `contains`/`index_of` (`@has_hook(@eql, function (ref T, ref
  T) Bool)` picks the hook, else bit equality), `sort` (stable merge
  sort over `<`, a `@compile_error` when `T` has none) and
  `sort_by(ref function (ref T, ref T) Bool)`. Tests in
  `tests/standard/src/Collections/list`. Book ch. 13 drops its
  insertion sort (or keeps it as an exercise and says `sort` exists).
- [30] `Testing.fail(message: Format)`: prints like a failed
  expectation and exits with the failure code. `expect_panic` is in
  step 3.5, since it needs the runner.

### 1.5 Map and range views, generic hashing (M) [7, 8]

- Hashing (`map.lilac:210`): replace `key.hash()` with an `if` value
  over `@has_method(K, hash, function (ref K) @bit64)`: the method, or
  `Hash.Wyhash` one-shot over the key's address and `@size_of(K)`.
  Guard the fallback: `@has_hook(@eql, function (ref K, ref K) Bool)`
  with no `hash` is a `@compile_error` "`K` has `@eql` but no `hash`",
  which reaches the user as `E042` at their `Map[…]`. Tests: `Int`,
  `Scalar`, a plain structure, and a run test for the error.
- `MapView[K, V]` (scoped, `next` failing with a `MapEntry` of `ref K`
  and `ref V`), `Map.view()`, `keys()`, `values()`; `Set.view()`.
  Checked against the map's count like `MemoryView`.
- `Range.view()` returning a scoped `RangeView` with a failing `next`.
- Walking a list without `using Standard.Memory`: there are no generic
  aliases, so move `MemoryView` (`Memory/memory_view.lilac`) to the
  `Standard` root, where `using Standard` already reaches it; `Memory`
  keeps using it by its new name.
- Compiler, small: the `E042` for `Set[Int]`'s inner map names "type
  `Standard.Int, Standard.Empty`"; print the instance (`Map[Int,
  Empty]`) in `instance_failure`'s message.
- Book ch. 8: drop the "limits" section; walk a map; ch. 3's counting
  loops may show `Range.view()`.

## Milestone 2: beginner syntax and messages (compiler, small)

### 2.1 String escapes (S) [35]

- `crates/lilac-lex/src/lib.rs`, `Lexer::escape` (line 803): `\t`,
  `\r`, `\0`, `\'`, and `\u{H…}` (one to six hex digits, written as
  UTF-8; a surrogate or a value past U+10FFFF is `E000` side output and
  the token still yields). Character literals take the same set.
- `SPEC.md` §2, appendix A's literal table, `lilac-lex/tests/progress.rs`
  still passes, lexer unit tests for each escape and each error.

### 2.2 Structure literal recovery (S) [14]

- `crates/lilac-parse/src/expr.rs`, `parse_struct_lit` (line 359):
  after a field name, a `:` reports one `E001` "a field's value is
  written `x = 1`" with a `Suggestion` replacing `:` by `=`, then
  parses the value as if `=` were there. Parser test: one diagnostic,
  the rest of the file parsed.

### 2.3 Missing `using` suggestions (S) [15]

- `crates/lilac-typeck/src/suggest.rs` (`suggest_path`, `head_names`):
  before the did-you-mean for `E023`/`E021`, look the name up in every
  loaded namespace (`Resolved`'s namespaces); when it is found, say
  "`List` is in `Standard.Collections`" and add a fix inserting
  `using Standard.Collections` on the line after the file's last
  `using` (the resolver has their spans), or at the top.
- The editor gets the quick fix through the existing `convert::fixes`.
  Run test for the message; an LSP test for the fix's edit.

### 2.4 Integer literal patterns (M) [2]

- `crates/lilac-typeck/src/literals.rs`, `literal_pattern` (line 296):
  a literal pattern on a structure scrutinee looks up the `@eql`
  overload `(T, @bitN)` (step 1.2 provides them; `Checker::find_hook`),
  checks the literal fits `@bitN`, and records the hook on the pattern
  (`HirPattern::Eql { hook, value }`, new).
- Lowering (`lilac-lower/src/control.rs`): a `match` with any `Eql`
  arm lowers as an `if` chain calling the hook, in arm order; a raw
  scrutinee keeps its switch. Such a `match` is never exhaustive, so
  as a value it needs `else`, with the error today's match values give
  without one. The constant evaluator folds the
  chain when the scrutinee is constant.
- Tests: `tests/language` (Int, Int8, Uint64, Scalar → `Character`
  later), a run test for the missing `else`. Book ch. 6 shows
  `match guess { … }` on numbers.

### 2.5 Conditions are `Bool` (M) [22]

- A new top-level declaration hook, `@condition: alias Bool`, in
  `lib/Standard/bool.lilac`. Checked like a platform hook
  (`lilac_hir::PLATFORM_HOOKS` neighbors: one definition, `E034`; the
  type must be a structure wrapping one `@bit8`, `E022`).
- Typeck (`check_logic` in `reflect.rs:319`, `HirExprKind::Not`
  construction, `!=` in `check_equality`): when the hook exists, the
  result type is the alias's type, built by wrapping the `@bit8`
  (a `Struct` of one field, which lowers to nothing extra); conditions
  (`if`, `loop if`, `and` operands) accept it by reading its field. No
  hook: unchanged, so `// no-standard` programs lower byte-identically.
- Tests: `$"{not x}"` prints `true`; a `Bool` local takes `a and b`.
  Book ch. 3 drops the 0/1 note.

## Milestone 3: library features

### 3.1 Bits types (M) [36]

**Done** (2026-11-08); see the friction plan's item 36 for where it
differs from this step.

- `scripts/numeric_types.pl`: generate `Bits8`, `Bits16`, `Bits32`,
  `Bits64` (`lib/Standard/bits*.lilac`), each over `@bitN`, with `=>`
  methods taking `self` by value: `and`, `or`, `xor`, `not`,
  `shift_left`, `shift_right` (logical; Debug panics past the width),
  `rotate_left`, `rotate_right`, `count_ones`, `count_zeros`,
  `leading_ones`/`_zeros`, `trailing_ones`/`_zeros`, `reverse_bits`,
  `swap_bytes`, `bit(i)` (a constructor), `get(i)`, `set(i)`,
  `clear(i)`; `@conversion` from `@bitN` for literals; `@format` in
  binary (`0b…`) with a hex form.
- Exact conversions: `UintN.to_bits()`, `IntN.to_bits()`,
  `Int.to_bits()` (`Bits64`), and `BitsN.to_uintN()`, `to_intN()`.
- Remove the ten bit methods from every integer type; move
  `tests/standard/src/Integers/bits.lilac` to `tests/standard/src/Bits`.
  `numeric_link.rs` and `numeric_differential.rs` gain the operations
  (no new intrinsics, but new code paths).
- Book: appendix A's operator note and ch. 18 show `Bits8` flags.

### 3.2 `Random` (M) [4]

- `lib/Standard/Random/random.lilac`: `Random` (wyrand state),
  `Random.new()` (seeded from `Os.fill_random`), `seeded(seed)`,
  `int_in(range: Range)` (unbiased, Lemire's method), `float()`,
  `bool()`, `shuffle[T](ref List[T])`, `pick[T](ref List[T])`.
- A program-wide generator: a global `Sync.Mutex[Optional[Random]]`
  (constant: `Mutex.new(.None)`), filled on first use, behind
  `Random.int(from, to)` and friends.
- Tests: `seeded` sequences are fixed (golden values), `int_in` stays
  in range, `shuffle` is a permutation. Book ch. 2 uses
  `Random.int(1, 100)` and drops `ref unknown`.

### 3.3 Command-line arguments (M) [6]

- `Os.Windows`: `GetCommandLineW` extern; add it to
  `toolchain/*-windows*/kernel32` stubs (`tests/toolchain.rs` checks).
- `Process.arguments() -> List[String]`: Linux and macOS read
  `Os.argument_vector`; Windows splits the command line by
  `CommandLineToArgvW`'s rules (written in Lilac, a pure function
  tested as a table in `tests/standard/src/Process`) and converts
  UTF-16 to UTF-8. `--libc` builds read `argv` as Linux does.
- Run test with `// build-arg:`-style arguments (extend `run.rs` with
  `// args:`). Book ch. 12 takes `seek to poem.txt`.

### 3.4 Case mapping (M) [28]

- `tools/unicode/gen_tables.py`: add simple mappings
  (`UnicodeData.txt` fields 12 to 14, already in `tools/unicode/ucd/`)
  and full ones (`SpecialCasing.txt`, unconditional only) plus case
  folding (`CaseFolding.txt`, C and F); add those two files,
  regenerate `Unicode/tables.lilac`.
- `Scalar.to_lowercase`/`to_uppercase` (simple),
  `String.lowercased`/`uppercased`/`case_folded` (full, by-`ref`
  receivers per [23]).
- `crates/lilac-cli/tests/unicode.rs`: every scalar against the
  tables' source data. Book ch. 12 drops its ASCII helper.

### 3.5 `lilac run` and panic tests (M) [26, 30]

- `crates/lilac-cli/src/main.rs`: `"run" => run::cmd_run`, which calls
  `build::build(args, false)`, runs the executable with inherited
  streams and the arguments after `--`, and exits with its code (101
  passes through). `lilac help` and the did-you-mean command list.
- `Testing.expect_panic(message: Format)`: writes a marker line to
  standard error; `lilac-cli/src/test.rs` counts a test that wrote the
  marker and exited 101 with that message as passed, and one that
  wrote it and did not panic as failed. Tests in
  `crates/lilac-cli/tests/testing.rs`.
- Book: every `lilac build` then `build/debug/x` becomes `lilac run`;
  ch. 11 shows `expect_panic` and `Testing.fail`.

### 3.6 Constant `List.new()` (M) [32]

- `List`, `String`'s heap form and `Map` hold `Optional[Allocator]`;
  `.None` means the default allocator, looked up at the first
  allocation (and kept there). `new` becomes `=>`, so it builds in
  place in a global initializer (`eval_built`).
- Tests: a `Sync.Mutex[List[String]]` global in
  `tests/standard/src/Sync`. Book ch. 16's log becomes a global.

## Milestone 4: language features (one commit each, in this order)

### 4.1 `ref` variables always dereference (L) [38]

Breaking, so first, before more code depends on today's rule.

- Typeck: a path whose declared type is a non-opaque `ref T` (a local,
  a parameter, a field) is checked as a `T` place everywhere: reads,
  operands, by-value arguments, receivers (much of this already holds:
  `r + 3` and `twice(r)` work today). What changes:
  - Arguments and structure literal fields of type `ref T`
    (`check_args`, `calls.rs:1082`; `check_struct_lit`,
    `expr.rs:1858`) no longer accept a bare `ref` variable; they take
    `ref place`, and `E010` gets a fix inserting `ref`.
  - `ref` of a `ref` variable (today `check_ref_of`'s "cannot take
    `ref` of a reference", `expr.rs:1184`) is the reference it holds: a `HirExprKind::Local` of
    type `ref T` used as the value, with no new HIR node. Lowering
    already reads a `ref` local's value as the address.
  - Assignment (`assign_checked`, `body.rs:673`): `r = value` checks
    `value` against `T` (reading through a `ref`-returning call) and
    stores through `r`; `r = ref place` checks against `ref T` and
    rebinds. Declarations: a `ref` variable is declared with
    `= ref …`, else `E010` "a `ref` variable is set with `ref`" with a
    fix.
  - Opaque references (`Types::is_opaque_ref`) are untouched.
  - Generic code follows the spelled type: a value whose type is a
    generic parameter is never dereferenced, so an instance with
    `T = ref X` behaves as the template reads. The template check and
    instances agree because the decision is made from the declaration's
    `TypeRef` before substitution.
- The ownership pass: passing `ref r` borrows nothing new (`r` is a
  reference already, as a `ref` local adds no sources today).
- Migration first: build `lib`, `tests` and `examples` with a
  temporary diagnostic for every use whose meaning or spelling changes
  (bare `ref` variables passed to `ref` slots, assignments that
  rebind), fix them (mostly inserting `ref`), then turn the rule on.
  Expect many sites in `Standard` (every `ref self`-style forwarding
  helper), so script the fix from the diagnostics' suggestions.
- Tests: `tests/language` program covering reads, arguments,
  assignment, declarations, a list swap and a generic `List[ref Int]`;
  run tests for the two errors and their fixes.

### 4.2 Static calls borrow their receiver (S) [23]

**Replaced** (2026-11-09) by readonly parameters
(`lilac-typeck/src/readonly.rs`); see the friction plan's item 23.

- `crates/lilac-typeck/src/calls.rs`: in `static_call` → `func_call`,
  when the member's first parameter is the bare `self` receiver
  (`lilac_ast::Param::is_receiver`), check the first argument against
  `T` and borrow it as `method_call` does (the `RefOf` at line 683 for
  a place, a statement temporary otherwise), passing it as `receiver`.
  A `ref T` argument is still accepted.
- Tests: `String.words("a b")`, `String.words(line)`, and that neither
  copies (a type whose `@on_copy` panics). Book ch. 8.

### 4.3 Functions that never return (M) [31]

- Parser (`parse_returns`, `items.rs:933`): `never` as the out list
  (a contextual word there, like `nothing`). `FuncDecl::never`.
- Typeck: a call to one is a value of any expected type
  (`Checker::call_value`, as `@panic`), and a body that can reach its
  end is an error ("a `never` function returns"; a new code with its
  page in `docs/errors/`). The ownership pass ends the path at the
  call (`places.rs`, where `@panic` does); lowering follows the call
  with `unreachable`.
- Library: `Os.exit`, `Process.exit`, `Testing.fail` and the platform
  `@exit` hook (`sigs::platform_hook_shape_ok` accepts `never`). Book
  ch. 12 drops the `return` after `exit`.

### 4.4 Guards on assignments, captures in `if` values (M) [20]

- Parser (`parse_guard`, `stmt.rs:231`): a guard after an assignment
  `x = f() else { … }`.
- Typeck (`check_guard`, `failure.rs:301`): the assignment form binds
  the call's outs to hidden locals as the declaration form does, then
  assigns the success out; `E059` applies unchanged.
- `if` values (`check_if_value`, `expr.rs:1708`): accept a capture
  condition, `if f() -> v: T then v else 0`, sharing
  `check_capture_if`'s binding (`failure.rs:269`); the capture's scope
  is the `then` value.
- Tests in `tests/language`; book ch. 9 and 14.

### 4.5 `else fail` (S) [19]

- Parser: `else fail` as a guard's whole `else`.
- Typeck (`check_guard`): the call's failure out types must equal the
  enclosing function's, in order (otherwise `E062`, capture mismatch,
  listing both); it
  lowers as assigning each failure out from the call's, then `fail`.
- Book ch. 9 and 12 shrink their three-line forwards.

### 4.6 Exhaustive `match` values (S) [21]

- `check_match_value` (`expr.rs:1763`): no `else` needed when the arms
  name every variant; otherwise the error lists the missing ones.
- Editor: a code action on a statement `match` that names some
  variants, "add the missing arms", inserting `.Name => {}` lines
  before the closing `}` (the `match` span gives the place). No
  diagnostic.

### 4.7 Generic argument inference (L) [11]

- `crates/lilac-typeck/src/calls.rs`, `func_call` (line 360): when
  `generic_args` is empty and the function has its own parameters,
  infer them instead of `generic_arity`'s `E044`:
  1. Check each argument with no expected type (`probe_args`,
     line 765, already does this for notes), skipping literals.
  2. Unify each declared parameter type with its argument's type,
     binding the function's own parameters (a new
     `lilac_ty::unify(pattern, actual, &mut bindings)`: structural,
     no conversions, `ref` matched exactly; `could_match` in
     `lib.rs:974` is the non-binding cousin).
  3. A parameter still unbound is `E044`, naming it ("cannot infer `T`;
     write `largest[Int](…)`"). Conflicting bindings are `E010` at the
     second argument.
  4. Then check the arguments for real against the substituted
     signature (literals now have their expected types).
- Function values (`ref id[@bit32]`) keep needing brackets; static
  functions of generic types keep `infer_bare` from the expected type.
- Tests: `tests/language` (one, two parameters, nested `List[T]`,
  `ref T`, a literal after a bound argument), run tests for the two
  errors, and every template still checks (`lib/Standard` builds).
  Book: drop the brackets from ch. 10, 11, 13.

## Milestone 5: checking

### 5.1 Dead top-level arms are checked (L) [34]

- `crates/lilac-driver/src/conditional.rs`: after `select` decides the
  live arms, for each conditional with dead arms, splice each dead arm
  in instead (`splice`, line 277) and run resolve and typeck on that
  program with diagnostics only (no lowering), in the same session's
  source map. Report its errors with a note "in the arm for
  `@builtin.Target.os == .Linux`", deduplicated against the live
  program's.
- Cost: one extra typecheck per dead arm. Run it in `lilac check`,
  `lilac test` and the language server, not in `build`
  (`Session::check_dead_arms`). Measure on `Standard.Os` first; cache
  by arm text if it is slow.
- Run test: a typo in a Windows-only arm fails `lilac check` on every
  host.

### 5.2 Fixed locals (S) [12]

- Parser: `name: T => value` inside a body declares a fixed local
  (`LetBinding::fixed`).
- Typeck: assigning to it, or passing `ref` of it where the callee
  writes (`@write`, a `ref` argument) is an error "`limit` is fixed";
  reading and `ref` for reading stay allowed. No hint for locals that
  could be fixed.
- Book ch. 3 introduces it beside `=`.

## Milestone 6: threads [25]

Carried out by `docs/threads-plan.md` (its phases 2 and 3:
thread-safety checks and `Standard.Threads`). When `Thread[Job].start`
lands, rewrite book ch. 16 over it and keep `Os.spawn` for chapter 18.

## Order and size

| Milestone | Items | Size |
| --- | --- | --- |
| 0 | book test | S |
| 1 | 1, 3, 5, 7, 8, 9, 10, 13, 16, 17, 23 (rename), 24, 27, 29, 30 | 2 to 3 days |
| 2 | 2, 14, 15, 22, 35 | 3 to 4 days |
| 3 | 4, 6, 26, 28, 30 (panics), 32, 36 | about a week |
| 4 | 11, 19, 20, 21, 23, 31, 38 | two to three weeks |
| 5 | 12, 34 | about a week |
| 6 | 25 | the threads plan |

Milestones 1 to 3 are independent of each other and can interleave;
within milestone 4 the order matters (4.1 first, as it is breaking;
4.3 before the library changes that use `never`; 4.7 last, as the
largest and as the book's generic chapters are rewritten once after
it). After milestone 4, reread the book from chapter 1 with the new
features and rewrite the passages that apologized.

## Risks

- **[38] is breaking** in quiet ways: an assignment that rebound now
  writes, and many `Standard` call sites gain a `ref`. The migration warning step exists so none is missed.
- **[22] touches every condition.** The no-hook path must stay
  byte-identical (the existing IR snapshot tests catch drift), and
  `Bool`'s layout must stay one `@bit8` so wrapping is free.
- **[11] inference** must not change which overload or instance an
  explicit call picks; explicit brackets keep today's path untouched.
- **[34] doubles typecheck time** for heavily conditional code; it is
  opt-in per command for that reason.
- **[7] byte hashing** is only correct for types compared by bytes;
  the `@eql` guard is what keeps `String`-like keys from silently
  breaking.
