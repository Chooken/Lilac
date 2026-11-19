# Architecture Review Plan

> Status: open, every decision made (2026-11-16); nothing implemented
> yet. Source: the architecture review of 2026-11-16
> (a read of the driver, type table, type checker, ownership pass,
> lowering, LIR, the LLVM backend, the module loader and the resolver; the
> language server was skimmed; bindgen, the parser's internals and
> `lib/Standard` were not reviewed).
> Goal: each fact the compiler works out is worked out once, in one place,
> by the earliest pass that can; nothing is identified by its span or its
> name's spelling; and a debug build runs the code the IR says it runs.
>
> Standing goal (owner, 2026-11-16): the core language is separate from
> the standard library, so that someone can write another one, smaller,
> or for one architecture, or for an operating system of their own. The
> compiler therefore knows no library's names or conventions. Phases 6
> and 10 are measured against that.
>
> This plan does not repeat `docs/book-friction-plan.md`. Where a phase
> makes one of its items fall out (34, dead top-level arms), it says so.

## Decisions (owner, 2026-11-16)

All seven are made. 1, 2, 4, 5 and 6 are the review's recommendations,
accepted as they stood; 3 and 7 came from the owner's goal above.

1. **Phase 1:** run the always-inline pass at `O0` now (1.1); the
   audited `unsafe` GEP module (1.2) follows it.
2. **Phase 4:** one rule for "live" (4.4). An error about a constant
   operand (`E037`, `E060`) is unconditional. An error about reaching a
   function (`E031`, `E035`, `E078`) needs a root; a compile with no
   root reports none.
3. **Phase 6:** a second standard library is a goal, so `main` comes out
   of the compiler entirely (6.4).
4. **Phase 8:** a second backend stays possible but is not planned soon.
   So: add the missing tests and tidy the trait now (8.1, 8.4), stop the
   IR text growing (8.5), and leave the existing routines where they are
   (8.2) until a second backend is actually started.
5. **Phase 0:** the math reference tables are checked in.
6. **Phase 9:** `E010` and `E060` are split into codes by what the user
   has to do to fix the error (9.7).
7. **Phase 10:** the owner asked for whatever fits the language best and
   for a custom operating system to be possible; 10.3 to 10.7 are the
   review's choices for that, each with its reason.

## Ground rules

- Every phase ends with the `AGENTS.md` gates green, and `AGENTS.md` is
  updated in the phase that changes what it describes.
- Every bug fix lands with a test that reproduces it first.
- Snapshots (`tests/ui/*.lir`, `*.ll`): Phases 2, 3, 4, 5, 7 and 9 change
  no generated code, so they stay byte-identical; a change there is a bug.
  Phase 1 re-blesses the `.ll` files once (helper calls become
  `getelementptr`s) and Phase 6 the lines naming `main`'s symbol. Each re-bless is
  its own commit, reviewed as a diff.
- Measure before and after any phase that claims a speed-up
  (`lilac check --timings` on a one-function program with `Standard`
  mounted, release compiler).

Order: 0 and 1 first (small, independent). Then 2 and 3 in either order.
4 needs 3; 5 needs 2 and 4. 6, 7, 8 and 9 are independent of each other;
7 is the largest and can wait. 10 follows 6.

---

## Phase 0: The gates pass on a fresh clone

**Why:** `crates/lilac-cli/tests/math.rs` reads its reference tables with
`include_str!` from `tools/math-reference/data/`, which `.gitignore`
lists, so `cargo test --workspace` and `cargo clippy --all-targets` do
not compile until someone runs `gen_tests.py`. Nothing runs the gates
but the person committing: there is no CI.

- **0.1 Reference tables.** Check `tools/math-reference/data/*.txt` in
  and drop the `.gitignore` line (decided). `gen_tests.py` is
  deterministic, so add a test that regenerates one small table and
  compares it, skipped without Python. The alternative, a `build.rs` that
  runs Python, makes Python a build dependency of the test suite.
- **0.2 CI.** One workflow running the three gates on Windows, Linux and
  macOS, with LLVM 18.1.8 installed as `AGENTS.md` describes. Tests that
  need Clang, libclang or `lld` already skip without them; the workflow
  should have them, and a job step should fail if a "skipping:" line
  appears, so a missing tool is not a silent pass.
- **0.3 Strays.** Delete the empty tracked `SPEC.md.new`. Rename the
  milestone test files (`m0.rs` to `m6.rs`, `m4_regressions.rs`) by area,
  which `docs/compiler-review-plan.md` Phase 9 left optional.

**Exit:** a fresh clone passes the gates with no manual step; CI is green
on the three hosts.

---

## Phase 1: Debug builds inline what the IR says is inline

**Why:** at `O0` the backend runs no LLVM passes
(`LlvmBackend::optimize_settings`, `crates/lilac-codegen-llvm/src/lib.rs`),
so `alwaysinline` is never acted on. Three things rely on it:

- every field and element address is a call to `.lilac.offset`
  (`Lower::offset_ptr`, `lower.rs`), written that way because inkwell's
  GEP builders are `unsafe` and the workspace forbids `unsafe`;
- `@ptr_add` is a call to `.lilac.ptr_add`;
- a `=>` function is `LirFunc::inline`, "backends must always inline it".

Disassembling a debug object confirms it: `.lilac.offset` is a three
instruction function called for `p.b`, and a `=>` function is an ordinary
out-of-line function. Debug is the mode with overflow checks and stack
traces already on, so it pays for these calls on top.

- **1.1 Run the always-inliner at `O0`.** `optimize_settings` returns a
  pipeline for `O0` too: the always-inline module pass alone (check its
  name against LLVM 18's `PassRegistry.def`; `default<O0>` is the other
  candidate and also runs it). This fixes all three at once and keeps
  `forbid`. `emit-llvm` runs the same pipeline, so its output shows what
  is built.
- **1.2 A safe GEP wrapper** (decided: after 1.1). One module in
  `lilac-codegen-llvm` with `#![allow(unsafe_code)]`, holding only
  `fn offset(builder, base, offset) -> PointerValue` over
  `build_in_bounds_gep` on `i8`. `forbid` cannot be overridden, so the
  workspace lint becomes `deny` and every other crate root states
  `#![forbid(unsafe_code)]`; a test greps that no other file allows it.
  This removes `.lilac.offset`, `.lilac.ptr_add` and their IR text, and
  gives LLVM less to inline in every mode. It is a cleanup once 1.1 is
  in, not a fix, so it does not hold 1.1 up. `AGENTS.md`'s line that the
  workspace lint stays `forbid` changes with it.

**Tests:** a backend test that an `O0` module has no `call` of
`.lilac.offset`, `.lilac.ptr_add` or a `=>` function; the run tests in
Debug (their output must not change). Re-bless `tests/ui/*.ll` once.

**Exit:** the disassembly above shows no helper calls; a debug build of
`bench/math` is measured before and after.

---

## Phase 2: Load and parse each file once

**Why:** the loader's `scan_usings` (`crates/lilac-module/src/lib.rs`)
lexes and fully parses every file to read its `using`s, then throws the
tree away; `parse_all` parses each file again. `builtin::with_builtin`
clones the whole `Project`, every source string included, on every
compile, and `FileUnit::src` duplicates what the `SourceMap` holds. On a
one-function program with `Standard` mounted (135 files), a debug
compiler spent 199 ms loading and 338 ms in the parse stage (which also
holds the conditional rounds of Phase 5) against 447 ms type checking.

- **2.1 The loader keeps the tree.** `FileUnit` holds the parsed
  `Program` and the file's lex and parse diagnostics (held, not emitted:
  the loader today ignores them and a broken file contributes no
  `using`s, which stays). `parse_all` becomes "emit the held diagnostics
  and hand over the trees". `Keep::Partial`'s parse-past-errors rule is
  unchanged.
- **2.2 No clone for `@builtin`.** `with_builtin` appends its three
  namespaces to the project it is given (the driver owns the `Project`
  after loading), and `FileUnit::src` goes: readers use the `SourceMap`.
- **2.3 Record where a namespace came from.** `Namespace` gets an
  `origin` (project, mounted library by index, builtin), set by the
  loader. It replaces `FileUnit::global_usings` and the string tests in
  `Session::select_tests` (`path.split('.')` against library names,
  `starts_with('@')`).

**Tests:** the loader's existing tests; a test counting lexer runs per
file (one) through a counting `Fs` or a debug counter; `--timings`
before and after.

**Exit:** each file is lexed once per compile; snapshots identical.

---

## Phase 3: HIR nodes have identities

**Why:** nothing in the HIR can be named except by its span, so spans
are used as keys, and a desugaring that reuses a span makes two nodes
one:

- last-use analysis names a read by `(LocalId, Span)`; its header says a
  desugaring can give two reads one span and degrades conservatively
  (`crates/lilac-typeck/src/liveness.rs`);
- `Pass::implicit: HashMap<Span, TypeRef>` (`places.rs`);
- `Checker::copyable_tests: HashMap<Span, TypeId>`;
- the conditional decisions, `HashMap<Span, Decision>` (Phase 5 removes
  that one).

Compound assignment, `extend_holes` and `bind_call_refs` already build
nodes that share spans. The next desugaring should not have to be
audited against every span-keyed table.

- **3.1 `HirId`.** `HirExpr` gets an `id: HirId`, unique within its
  function body. Assign it in one numbering walk over the finished body,
  before `liveness::last_uses`, so cloned subtrees get distinct ids
  whatever built them; nodes the ownership pass adds take fresh ids from
  the function's counter. About 130 `HirExpr { … }` literals gain the
  field (a `HirExpr::new` keeps that mechanical).
- **3.2 Migrate the tables.** `last_uses` returns `HashSet<HirId>` and
  loses its "same span, different point" fallback; `Pass::implicit` is
  keyed by `HirId`. `copyable_tests` is recorded before numbering, so
  carry the fact on the node instead: the folded test keeps the tested
  type (an expression kind lowering reads as its literal answer), and
  `Pass::copy_facts` reads it from the condition it is already walking.
- **3.3 Leave what is about source.** `template_errors` compares
  diagnostics across instances, and the language server's hint tables
  are about source positions; both stay keyed by span, with a comment
  saying why.

**Tests:** a test where two reads of one local share a span (a compound
assignment on a type with an `@on_copy`) and the last-use move is still
found; the ownership tests unchanged.

**Exit:** `rg "Hash(Map|Set)<\(?(LocalId, )?Span" crates/lilac-typeck`
finds only `template_errors`.

---

## Phase 4: One constant evaluator, owned by the frontend

**Why:** the constant evaluator is methods on lowering's `Lower`
(`crates/lilac-lower/src/constant.rs`), so every pass before lowering
that needs a constant has grown its own:

- `literals.rs` folds all-literal arithmetic on the AST with a second
  `Value` type;
- `indices.rs` re-finds `E037` for templates with a guess ("a condition
  that reads no local may be constant");
- reflection, `@array_len`, `@needs_drop`, `@test_*` and `@layout_*`
  each fold themselves, the last two into a `match` over every index;
- the driver builds a whole `Lower` (every symbol, every layout) to fold
  one selector (`lilac_lower::evaluate_selectors`).

What it costs the language: `@array(T, N)` takes only a literal `N`
(`resolve_array` reads the token's text), because nothing can evaluate
`BUFFER_SIZE` when types are resolved. What it costs the pipeline:
`E037`, `E038` and `E060` are found by lowering and reported after it,
so "does this program check" needs lowering.

- **4.1 Extract the evaluator.** A crate `lilac-const` (depends on
  `lilac-hir`, `lilac-ty`, `lilac-float`, `lilac-layout`) holding
  `Value`, the integer and float kernels and the HIR walk. It evaluates
  on `NumOp`, not `lilac_ir::ArithOp`; lowering keeps the `NumOp` to
  `ArithOp` table. What it needs from its caller is a small trait:
  a type's size and alignment, a function's body by `FuncKey`, a
  constant's value by `DefId`, a layout's tag numbers. `Lower`
  implements it first, so this step changes no behavior.
- **4.2 Typeck implements the trait.** Sizes come from `Checker::sizes`,
  bodies from `out.funcs` (a `=>` callee not yet checked is checked on
  demand, as `request` already does for signatures). The literal folder
  keeps its typing rules (a literal takes its type from context) and
  calls the shared kernels, so its `Value` type goes.
- **4.3 Report in typeck.** A global's initializer is evaluated when the
  global is checked (`E038`); each concrete body's constant `@array_at`
  indices and constant panics are found after the body is checked
  (`E037`, `E060`), with the arm rule unchanged: an arm a constant
  condition rules out is skipped. Typeck records each constant
  condition's outcome on the HIR node, and lowering reads it instead of
  evaluating again (`Lower::outcome` and `known_condition` shrink to
  lookups). `indices.rs` and its guess go: a template's `Unanswered`
  condition is simply not constant. The caller traces these errors carry
  come from the call graph, so the driver still attaches them after
  lowering; the errors themselves no longer wait for it.
- **4.4 One meaning of "live"** (decided). Today `E037` and `E060`
  fire in functions nothing calls, `E031`, `E035` and `E078` only after
  DCE, and DCE does nothing when a compile has no root, so a library
  checked alone treats every lowered function as live
  (`check_live_compile_errors` walks whatever is left). Write the rule
  down in `SPEC.md` and make the five agree: an error about
  a constant operand (`E037`, `E060`) is unconditional, as now; an error
  about reaching a function (`E031`, `E035`, `E078`) needs a root, and a
  rootless compile reports none of them, since nothing is reached.
- **4.5 Constant array lengths.** `@array(T, N)` accepts a constant
  expression of an integer type. Type syntax is resolved before bodies,
  so the length's constant is checked on demand, with a cycle (a
  constant whose type needs its own value) reported like `E074`. Update
  `SPEC.md`; `StringInline`'s repeated literal is the first user.
- **4.6 (optional) Tables instead of matches.** `@test_name(i)`,
  `@test_function(i)` and the `@layout_*(T, i)` listings become a read of
  a constant data table by index (bounds checked as `@array_at` is),
  replacing the generated `match` and the 65,536-leaf limit's reason.

**Tests:** the constant-fold unit tests move with the code; every
`E037`/`E038`/`E060` fixture passes unchanged; a new fixture reports all
three from `lilac check` on a program whose lowering would `bug!` if
reached (to prove they no longer need it); array lengths from a
constant, from a `=>` call, and the cycle.

**Exit:** `lilac-lower` holds no evaluator, only a table from `NumOp`
to `ArithOp`; `evaluate_selectors` is gone (Phase 5 removes its caller,
until then it calls `lilac-const` directly).

---

## Phase 5: Top-level conditionals are resolved once

**Why:** `crates/lilac-driver/src/conditional.rs` decides conditional
items in rounds, and each round resolves the whole program into scratch
diagnostics, builds a new `Types`, type checks the selectors and builds
a `Lower`. It finds each conditional again by its `Span`, and decides
which scratch errors to keep by whether a diagnostic's primary span lies
inside the condition (`report_stuck`). The editor loses the conditions'
value and type sites, because each round's definitions are its own. And
an arm that is not selected is never resolved, so it is never checked:
friction item 34.

- **5.1 Guards in the definition table.** The resolver defines the items
  of every arm, each `Def` carrying `guard: Option<GuardId>` (the
  conditional and arm it sits in; a nested conditional's guard has a
  parent). A guard is undecided, live or dead. Lookup sees a guarded
  definition only when its guard is live; two arms may declare one name,
  and `E020`/`E054` compare only definitions that can be live together.
  A file's `using`s in an arm are guarded the same way (the loader
  already loads every arm's).
- **5.2 Decide guards in typeck.** Before hooks are collected, typeck
  checks each undecided outermost selector with the evaluator of Phase 4
  and marks its arms. A selector that fails to check is held (its
  diagnostics stay in the `Sink`, which already holds per-body) and
  retried after another guard is decided, since it may name an item that
  guard declares; when no guard makes progress the held errors are
  reported, or `E039`. This is the same fixpoint as today, but over the
  selectors only: one `Resolved`, one `Types`, one `Checker`, and no
  `Lower`. `park_hooks` stays as the way a selector checks only what it
  reaches.
- **5.3 Delete the driver's rounds.** `conditional.rs`, its `Sites`
  merge, `check_selectors`, `usings_of`'s refresh and the span-keyed
  `splice` go. The conditions' editor sites are ordinary sites of the
  one check.
- **5.4 Dead arms (friction item 34).** Every arm's definitions now
  exist, so typeck can check a dead arm's bodies without a second
  resolve, never lowering them. Which definitions a dead arm's body sees
  is that item's design question (a body under a dead guard that names
  an item declared in several arms of another conditional needs the
  arm matching its own, not the live one). This phase makes it
  possible and leaves the policy to item 34.

**Tests:** every conditional-item fixture unchanged, including the ones
where a selector waits on another conditional and where one is stuck; an
editor test that a condition's member and tag sites complete; `--timings`
before and after on `Standard` (its `Os` files are the heavy users).

**Exit:** one `lilac_resolve::resolve` call per compile.

---

## Phase 6: `@entry` reaches the program explicitly

**Design kept (owner, 2026-11-16):** `@entry` is the real entry point and
`main` is the runtime library's name for what it calls. A different
runtime library may call the program's function something else, so the
compiler must not pass `main` in or know the name. (This is how Zig's
`std.start` reaches `@import("root").main`.) The first draft of this
phase passed `main` to the hook, which would have blessed the name; it is
withdrawn.

**Why:** the idea is sound; the mechanism is implicit. Inside the
top-level `@entry`, any name found nowhere falls back to the program's
root namespace (`Checker::in_entry`, `lookup_head`,
`Resolved::root_item`). Measured on the current compiler:

- A program whose `main` takes a parameter gets `E022` at
  `Standard/Runtime/runtime.lilac:19` (`main()`), not at its own `main`.
  The contract "the program defines `main: function () nothing`" is
  written nowhere the error can point to.
- Every unfound name in the body is taken for the program's. A typo in a
  runtime library's `@entry` (`helpr()`) reports nothing under `lilac
  check` or in the editor, and under `lilac build` is `E032` "the program
  has no `helpr`", which tells the user to define the library's
  misspelled helper.
- Outside an executable the hook is dropped through an `ErrorGuaranteed`
  that reports nothing (`Unreported::DroppedEntry`,
  `State::Unusable`), and the driver passes `require_entry && !testing`
  to keep a test build from tripping it.
- The compiler still knows `main` itself, so the name is not yet the
  library's: an `export` or `extern` may not be named `main` (`E055`,
  `E028`); a root `main` alone is not `.root.`-prefixed
  (`namespace_prefix`) and the backend renames it `.lilac.main`; DCE
  roots every function named `main`; the driver roots exports only when
  a `main` exists; the language server compiles a file alone when it
  declares `main` (`declares_main`).

- **6.1 An explicit path to the root.** `@root.name` names an item of
  the program's root namespace, whatever its visibility, as
  `@builtin.name` names a generated one; `Standard.Runtime` writes
  `@root.main()`. It is accepted where the fallback applies today (the
  top-level `@entry`), so no library code gains a dependency on the
  program that it does not already have. Every other name in the body
  resolves as in any function: a typo is `E021` again, in every mode.
  `in_entry`'s fallback in `lookup_head` and the call path goes.
- **6.2 A missing root item.** In an executable, `@root.main` with no
  root `main` is `E032` at the path, worded as now. Outside one, that
  expression alone is poison with no diagnostic, the rest of the body is
  checked and reported, and the hook is left out of lowering by a named
  state of its own, not an unreported error.
- **6.3 Shape errors land on the program.** When a call through `@root`
  does not fit the item it found (arity, argument or out types), the
  primary label is the program's declaration and the runtime's call is
  the secondary one: "`main` must be `function () nothing`:
  `Standard.Runtime`'s `@entry` calls it with no arguments".
- **6.4 Take `main` out of the compiler** (decided: all of it).
  - Mangle a root `main` as `.root.main` like every other root
    function. The C `main` wrapper then no longer collides, so the
    backend's `.lilac.main` rename and the two reservations (`E055`,
    `E028`) go.
  - The root of a compile is what the entry stub reaches (an
    executable), or what `@entry` names through `@root` (a check with a
    runtime mounted); DCE and the driver stop looking for a function
    named `main`. A compile with no runtime at all has no root, so the
    `// no-standard` fixtures and the driver's unit tests that rely on
    pruning define a small `@entry`, or mount `tests/libs/TinyRuntime`.
  - The language server's `declares_main` (a file that compiles alone)
    asks instead whether the file defines a root item some mounted
    library's `@entry` names through `@root`; with no such library it
    falls back to the folder rule.

**Tests:** fixtures for a wrong-shaped `main` (error at the program's
`main`), a typo in a runtime's `@entry` under `check` and `build`
(`E021` both times), and a runtime whose entry is `@root.start()`
building and running; `tests/libs/TinyRuntime` and
`lib/Standard/Runtime` move to `@root.main()`; update
`docs/errors/E032.md` and `SPEC.md`.

---

## Phase 7: LIR names things by id

**Why:** LIR is a text format held in memory. A register, place, label,
symbol and layout name is a heap `String` (`names.rs` made them distinct
types, not cheap ones); every pass keys `HashMap`s by them; and several
facts are read off a name's spelling:

- the calling convention: `is_extern && !name.starts_with(".lilac.")`
  (`LirFunc::uses_c_abi`);
- a backend leaf: `LirCallee::Builtin(String)`, matched by name in the
  verifier, the tracer and the backend;
- the program's root: `name == "main"` in the driver, DCE, lowering's
  symbols and the backend;
- hidden glue in traces: `starts_with(".lilac.")` (`trace::is_hidden`).

Take the steps in this order; the first two are small and remove the
spelling tests, the third is the large one.

- **7.1 Leaves are an enum.** `LirCallee::Builtin(Leaf)` with one
  variant per leaf (`PtrAdd`, `Memcpy`, `TraceHead`, `LinuxSyscall`, …),
  displayed as today. `Intrinsic::leaf_builtin` returns it.
- **7.2 Facts are fields.** `LirFunc` gets `abi: Abi` (`Place`, `C`) and
  `origin` (`User`, `Runtime`, `Glue`), set by whoever builds the
  function; `LirModule` records its root function (`None` for a library),
  set by the driver (the entry stub of an executable, or what Phase 6
  settles on for a check) rather than found by the name `main`.
- **7.3 Indices.** `Reg`, `PlaceName` and `Label` become indices into
  per-function tables that keep the names for printing; `Symbol` and
  layout names become indices into module tables. The printer's text is
  unchanged, so the snapshots prove it. `LirTy::Named(String)` becomes a
  layout id plus the fixed builtin aggregates as variants.

**Tests:** snapshots byte-identical; the verifier's tests; a verifier
test that a `C` function named `.lilac.x` is treated as `C`.

---

## Phase 8: The backend's hand-written IR

**Why:** about twenty routines are LLVM IR text in Rust string
constants, some with token replacement per width, linked in with
`append_ir`: `fmod` (after musl), `trunc`/`floor`/`ceil`/`round`/
`roundeven`/`fmin`/`fmax`, the round-to-odd fused multiply-add, the half
conversions, `memcpy`/`memmove`/`memset`/`memcmp`, TLS setup, thread
`clone`, `__chkstk` and the native entry (`float.rs`, `lower/math.rs`,
`native.rs`, `threads.rs`, `runtime.rs`). They are tied to LLVM 18's
text syntax, the LIR verifier never sees them, and they are why the
`Backend` trait has one honest implementor: a second backend would
rewrite each.

- **8.1 Inventory and tests first.** List each routine with what tests
  it (`numeric_differential.rs` covers the float ones bit for bit). Any
  without a differential or conformance test gets one before anything
  moves.
- **8.2 Move the pure computations** (decided: not now). The float routines
  and the four memory functions make no OS call and use only integer
  operations, so they can be written once for every backend, as
  `lilac_ir::runtime` already does for byte buffers and formats. Two
  ways: LIR built in Rust like the rest of that module, or Lilac source
  the driver appends like `@builtin` (a `@runtime` namespace over the
  integer intrinsics, checked on first use). Lilac source is far easier
  to read and review against musl; it needs `LirFunc` flags for weak
  linkage and "no builtins" (so a `memcpy` loop is not turned into a
  call to itself). This waits until a second backend is started: it is
  that backend's first step, not work to do ahead of it. Until then
  8.1, 8.4 and 8.5 are the whole phase, and 10.8 takes the OS-specific
  pieces out by another road.
- **8.3 Keep what is the target's.** Assembly (`clone`, the Linux entry,
  `__chkstk`), TLS layout and the thread-local slots stay in the
  backend. With 1.2 done, `.lilac.offset` and `.lilac.ptr_add` are
  already gone.
- **8.4 The trait.** Drop `Backend::build_exe_and_run` (a stub marked
  post-v1) until something implements it, and pass the backend a
  `Target` (it re-parses the triple string for the architecture and
  tests `triple.contains("linux")` for the relocation model).

- **8.5 Keep the door open.** A second backend is not planned, but
  nothing should make one harder than it is today:
  - No new pure computation is written as LLVM IR text. A new float or
    memory routine goes in `lilac_ir::runtime` as LIR, where every
    backend gets it and the verifier sees it. `AGENTS.md` says so.
  - 8.1's inventory is kept as the list of what a backend owes: each
    leaf (Phase 7.1's enum is that list in code) and each routine still
    in IR text, with the test that pins its behavior. A second backend
    is then a known amount of work.
  - The `Backend` trait stays, and the rule that only
    `lilac-codegen-llvm` links LLVM stays.

**Tests:** `numeric_differential.rs`, `numeric_link.rs` and
`tests/run/c_own_memory` unchanged in Debug and Release on the six
native targets.

---

## Phase 9: Smaller structural cleanups

Independent items; take them when the code is open anyway.

- **9.1 Crate layering.** `lilac-bindgen` uses `lilac-manifest` for its
  TOML reader, and `lilac-manifest` depends on `lilac-driver` for
  `Session`, so bindgen builds the whole frontend. Split the reader into
  `lilac-toml` (std-only), and move `Settings::apply` to where the
  session is (the driver takes a plain config struct the manifest crate
  fills).
- **9.2 `Session` is inputs and outputs.** Split the configuration
  (target, mode, entry, libraries, build folder, usings, flags) from
  what a compile produced (`project_files`, `analysis`, `tests`,
  diagnostics). `on_stage`'s `&'static str` stage names become an enum.
- **9.3 `Def` by kind.** `scoped`, `tagless`, `tag_type`, `tag`,
  `members`, `hooks` and `slots` sit on every `Def`; move each into the
  `DefKind` variant it belongs to.
- **9.4 `Checker` state.** About fifty mutable fields. Group them by
  what owns them: instances and the queue; type layout state
  (`type_states`, `sizes`, `type_stack`, `type_counts`, `deferred_refs`);
  the recursion and budget limits; the reflection assumptions. No
  behavior change.
- **9.5 Type table.** `TypeRef::plain` and `writable` have the same
  body: keep one. `TypeKind::Param` is interned by `(index, name)` with
  no owner, so every generic's first `T` is one type; add the owning
  `DefId` so a parameter that escapes its declaration unsubstituted is a
  different type, not a silent match.
- **9.6 One "ends the path" rule.** `liveness.rs`, `places.rs` and
  `body.rs` each test for `@panic`/`@trap`/`@compile_error` (the last by
  comparing the callee's name to `"@panic"`). One function on `HirExpr`,
  used by all three and by lowering.
- **9.7 Diagnostic codes** (decided). `E010` is used at about 54
  sites for unrelated errors (a `ref` array element, a bad array length,
  `ref` mismatches, literal patterns, `==` on two types), so `lilac
  explain E010` explains none of them; `E060` covers both literal ranges
  and constant panics. Split by what the user has to do to fix it, each
  with its page.

## Phase 10: A second standard library can be written

**Why:** the standing goal above. The compiler is already close: its
sources name `Standard` only in help text, the hooks (`@entry`, `@exit`,
`@compiler_print`, `@format`, the operators) are found by shape, and a
hand-written runtime of three hooks compiles to the link step on the
host, with its entry function named `start`. What is left, beyond
Phase 6:

- **10.1 Keep the property tested.** A fixture library beside
  `tests/libs/TinyRuntime` that shares nothing with `Standard`: its own
  hooks, an entry that is not `main`, its own `@test_entry` reading
  `LILAC_TEST` (the one protocol between `lilac test` and a runtime;
  document it in `SPEC.md` as that). One run test and one `lilac test`
  over it, on every host, so a change that quietly leans on `Standard`
  fails.
- **10.2 Diagnostics name no library.** `raw_operator_help`
  (`crates/lilac-typeck/src/expr.rs`) tells the user to "use
  `Standard`'s `Int32`", from a fixed table of `Standard`'s type names.
  Find the type by shape instead (a visible structure of one field of
  that bit type that has the hook), and say nothing when none is in
  scope. `E033`'s help says "mount `Standard`"; word it as "a runtime
  library, such as `Standard`".
- **10.3 Link stubs follow the library.** Native mode links against
  hand-written stubs in `toolchain/` (`kernel32.lib`, `libSystem.tbd`,
  …) that list exactly what `Standard.Os` declares (`tests/toolchain.rs`
  enforces it), so another library calling one more `kernel32` or
  `libSystem` function does not link natively. `SPEC.md` §9 already says
  where this belongs: "libraries to link are declared in the package
  manifest, never in code". So:
  - A mounted library may have a `lilac.toml` of its own with an
    `[imports]` table mapping a system library to the namespaces whose
    `extern`s it provides: `"kernel32.dll" = ["Os.Windows"]`,
    `"/usr/lib/libSystem.B.dylib" = ["Os.MacOs"]`. (Today a `lilac.toml`
    below a root only marks another project; at a library's mount root
    it becomes that library's manifest. Only `[imports]` is read there
    at first.)
  - At link time the compiler writes the stub itself from the `extern`s
    that survived DCE: a COFF import library per DLL, a `.tbd` per
    dylib. Nothing is checked in, and nothing lists a function twice.
  - `Standard` gets that manifest. Its Windows `extern`s come from three
    DLLs but share `Os.Windows`, so they are regrouped one namespace per
    DLL, as the SDK has one import library per DLL.
  - `toolchain/`'s stubs, `LinkInfo::system_libs` and
    `tests/toolchain.rs` go. An `extern` no `[imports]` entry covers
    links as today, from `--link-arg=`.
  - Spike first: that `lld-link` accepts an archive of short import
    objects written without LLVM's import-library writer (inkwell does
    not expose it). If it does not, the fallback is `.def` and `.tbd`
    text shipped in the library and the import library built at package
    time.
- **10.4 A target with no OS links.** `lilac build
  --target=x86_64-unknown-none` stops with "cannot link executables",
  and no command writes an object, so today the only output for a custom
  operating system is `emit-llvm` text with no entry stub. `lilac build`
  should simply work there, as it does everywhere else:
  - `Target::link_info` answers for `Os::None`: the ELF flavor of the
    sysroot's `lld`, static, nothing linked in.
  - The entry is `.lilac.native_entry` taking no arguments (the count
    zero, the vectors null), as on Windows. It assumes a stack.
  - Two manifest settings, with flags: `link.script` (a linker script,
    which is how a kernel says where it loads) and `link.entry` (another
    entry symbol, for a boot stub that must set the stack up before it
    jumps to `.lilac.native_entry`). `link.args` already passes anything
    else, `--oformat=binary` included. Both are new `SETTINGS` rows, so
    the project template states them.
  - `lilac build --emit=object` writes the object and stops, for a build
    that links with its own tools.
- **10.5 Assembly functions.** An operating system cannot be written
  without a few instructions the language has no words for: setting the
  stack pointer, port I/O, control registers, `hlt`, the return from an
  interrupt, its own system-call instruction. Today the only way is an
  assembly object built with an outside assembler and passed by
  `--link-arg=`. The backend already feeds LLVM's assembler module-level
  assembly for its own entry and `clone` (`append_assembly`); give the
  language that door:

  ```lilac
  if @builtin.Target.arch == .X86_64 {
      port_write: assembly function (port: @bit16, value: @bit8) nothing {
          "movw %di, %dx"
          "movb %sil, %al"
          "outb %al, %dx"
          "ret"
      }
  }
  ```

  It is `extern` with a body: the C ABI and an unmangled symbol exactly
  as `extern` and `export` have them (`extern "name"`'s link-name form
  too), top-level and not generic (the `export` rules, `E055`), and the
  body is string literals, one line of assembly each, passed to the
  target's assembler under the function's label. The compiler checks the
  signature and nothing inside, as with `extern`. `assembly` is
  contextual, only before `function`. Which architecture a body is for
  is an ordinary conditional item, so nothing new is needed there.
  Chosen over inline assembly with operands and clobber lists, which is
  a second language inside the first; a call per privileged instruction
  costs nothing that matters. An assembler error must come back as a
  diagnostic at its line's string (spike: LLVM's diagnostic handler
  through inkwell).
- **10.6 Code generation with no OS.** Read and settled:
  - The trace head and panic depth are plain globals on any OS but
    Windows, Linux and macOS (`runtime::thread_slot`), so a program
    with no OS runs with stack traces on. They are then one per
    program: a library that starts threads or cores of its own turns
    stack traces off, until an optional platform hook lets it hand the
    compiler a per-thread slot (found by shape, like the others; not in
    this plan).
  - x86-64 with no OS is built without the red zone (every function
    `noredzone`): an interrupt arriving on the same stack would
    overwrite it. Nothing sets this today.
  - `build.code-model` (`small` by default; `kernel`, `large`), since a
    kernel linked in the top 2 GB cannot use the default.
  - SSE stays on, since floats and aggregate copies use it. Documented
    as two duties of the library: turn it on before the first Lilac
    function runs, and save its state in interrupt stubs. A soft-float
    mode would need float routines nothing links today; not planned.
- **10.7 Proof: `examples/bare`.** A program with its own three hooks
  and no library that boots in QEMU and writes a line to the serial
  port, on a `virt` machine (aarch64 or riscv64), where the kernel is
  entered at its ELF entry with no boot protocol: a boot stub as an
  assembly function sets the stack and jumps to `.lilac.native_entry`,
  and the UART is a memory-mapped byte. Run by hand, as `examples/gpu`
  is; its README is the page that says what a library for a new OS has
  to provide. x86-64 needs a boot protocol (UEFI, or a bootloader's),
  which is a later example.
- **10.8 Later: the compiler's own OS leaves.** `@linux_syscall`,
  `@linux_thread_clone` (with its TLS setup, 370 lines of IR text in
  `threads.rs`) and `@spin_hint` are Linux's and the processor's
  conventions living in the compiler. With 10.5 they can be assembly
  functions in `Standard.Os.Linux`, and `E035` goes with them. This is
  the same separation as Phase 6, and it shrinks Phase 8; it waits until
  assembly functions have been used in anger.

**Tests:** 10.1's fixture; a UI fixture for 10.2 with and without a
matching type in scope; for 10.3, the native run tests on Windows and
macOS (they link through the generated stubs) and a program calling a
`kernel32` function `Standard` does not declare, from a second library's
`[imports]`; for 10.4, a CLI test per `*-none` target that `lilac build`
writes a static ELF whose entry is the expected symbol, and one with
`link.script`; for 10.5, parser and resolver fixtures, a run test on
each host architecture calling an assembly function that adds two
numbers, and a bad instruction reported at its line; for 10.6, a backend
test that x86-64 with no OS marks functions `noredzone`.

---

## Not planned: a control-flow IR

Three passes walk the HIR tree and each encodes loops, `break`,
`continue`, early exits and the failure flag: `liveness.rs` (backward),
`places.rs` (forward, 2,500 lines, and it rewrites the tree) and
lowering's `control.rs`. A control-flow graph between HIR and LIR would
state those rules once, and ownership, last uses and constant-condition
pruning would run on it. It is the largest change this review could
propose and nothing is broken today: the ownership lattice has its laws
unit tested. It is recorded here so the option is not lost; revisit it
if a fourth walker is needed or the ownership rules grow again.
