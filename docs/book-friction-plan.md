# Book friction plan

> Status: open, 2026-11-02. Collected while writing `docs/book/`, the
> beginner's book (chapters 1 to 18 and two appendices). Every listing in
> the book compiles; this is the list of things the book had to work
> around, apologize for, or explain away, with a plan for each.
>
> Each item says **where** the book hit it, **what** is wrong, and
> **the plan**. The plans keep to the project's standing rules:
> `Standard` is not blessed (the compiler names no library type; prefer
> hooks it finds by shape), operators take exact signatures (write the
> mixed hooks rather than adding conversions to lookup), no noisy
> warnings (editor hints instead), moves are opt-in, and every arm is
> checked.
>
> When an item is fixed, update the book listing that works around it
> (the "where" line names it) and drop the apology from the prose.

## Priorities

The items are grouped by area below. By how much each would improve the
first chapters, the order to take them in is:

1. **Phase 1, small library fixes** (no compiler work): 3 `parse` from
   text, 5 `exit` code type, 7 map typos, hashing and views, 13 naming,
   16 template usings, 17 `Box` access, 23 the `repeat` rename,
   26 `lilac run`, 27 E022 wording, 29 list helpers, 30 `Testing.fail`.
2. **Phase 2, beginner syntax**: 1 mixed `==` hooks, 2 integer literal
   patterns, 14 structure literal recovery, 15 `using` suggestions,
   22 condition values as `Bool`, 35 string escapes.
3. **Phase 3, library features**: 4 `Random`, 6 command-line arguments,
   8 range and list views, 28 case mapping, 36 a bits type, and 25 the
   threads plan.
4. **Phase 4, language features**: 11 generic argument inference,
   19 failure forwarding, 20 guards on assignments and capture values,
   21 exhaustive `match` values, 31 functions that never return,
   38 `ref` variables always dereference, 23 static calls borrow the receiver.
5. **Phase 5, checking**: 34 top-level conditional arms, 12 read-only
   locals.

Declined: the `for` loop (8), dangling-`ref` checks (18), literal
default types (23) and `return` with a value (37). Decided as proposed
or with changes: 7, 14, 16, 23, 25, 36, 38.

## Numbers and literals

### 1. `==` between an `Int` and a literal needs `as Int`

- **Where:** ch. 3 onward (`if n % 2 == 0 as Int`), ch. 13 `is_even`,
  ch. 15 `Evens`; `!=` too.
- **What:** `<`, `+` and the rest take a literal on either side because
  `scripts/numeric_types.pl` writes mixed hooks (`@add: function (lhs:
  Int, rhs: @bit_native) Int`). `==` has no mixed `@eql`, so it falls to
  bit equality, which needs one type: `E010 "== needs identical types,
  found Standard.Int and @bit_native"`. Beginners hit this in their
  first `if`.
- **Plan:** in `numeric_types.pl`, emit `@eql: function (lhs: T, rhs:
  @bitN) Bool` and the mirrored `(lhs: @bitN, rhs: T)` for every integer
  and float type, beside the existing mixed arithmetic hooks. No
  compiler change: `check_equality` already finds an `@eql` overload by
  exact operand types. `!=` follows, since it is `not` of `==`. Then
  remove every `== 0 as Int` from the book and from `lib/Standard`
  (`grep -rn "as Int$\|as Int)" lib`). The E010 help already suggests
  this hook, so the message stays right for user types.

### 2. No integer literal patterns in `match` over `Int`

- **Where:** wanted in ch. 2 (the guessing game's replies) and ch. 6;
  the book uses `if` chains instead.
- **What:** `match n { 3 => ... }` on an `Int` is `E010 "literal
  patterns need a bit container scrutinee"`. Literal patterns work only
  on raw `@bitN` values, which beginners never see.
- **Plan:** let a literal pattern match any scrutinee type that has an
  `@eql` with the literal's container type (item 1 provides it for every
  number type; a user's type gets it by writing the hook). Typeck's
  `literal_pattern` checks the literal fits the hook's right-hand type;
  lowering emits the arms as an `if` chain of `@eql` calls in arm order
  (a raw scrutinee keeps today's switch). Such a `match` is never
  exhaustive, so it needs an `else`, as today. Character patterns on
  `Scalar` (`'a' =>`) come the same way.

### 3. `Int.parse` takes a `@byte_buffer`

- **Where:** ch. 2 and 9: `Int.parse(line.bytes().unsafe_slice())`,
  explained as "the one awkward bit".
- **What:** a beginner's first input-parsing line reaches for an
  `unsafe_` method.
- **Plan:** give the numeric `parse` functions a `text: Format`
  parameter, gathered with `gathered.lilac` like `String.contains`
  (a literal in place, else a copy), in `numeric_types.pl` and
  `float_format.lilac`. Keep the byte form as `parse_bytes`. Then
  `Int.parse(line)` works for a `String`, a literal or an f-string.

### 22. Conditions print as `0` and `1`

- **Where:** ch. 3: `$"{a > 2}"` prints `true`, but `$"{not (a > 2)}"`
  prints `0` and `$"{a > 2 and a < 5}"` prints `1`.
- **What:** `not`, `and`, `or` and `!=` are built in and produce
  `@bit8`, while the comparison hooks return `Bool`. The same value
  prints two ways, and a `Bool` variable can't hold `not x` without a
  conversion.
- **Plan:** keep the compiler from naming `Bool` by finding the
  condition type through a hook, as `@compiler_print` is found: a
  top-level `@condition: alias Bool` declaration in `Standard` (checked
  like a platform hook: one definition, a structure over `@bit8`).
  When it exists, `not`/`and`/`or`/`!=` produce that type (wrapping the
  `@bit8` result, which is free since the structure is one field), and
  without it they stay `@bit8`, so `// no-standard` programs are
  unchanged.

### 23. Methods can't be called on literals

- **Done** (2026-11-09), by readonly parameters in place of the plan
  below (SPEC §5, "Readonly parameters"): a `readonly T` parameter
  takes its argument with no `ref`, borrowing a place where it is and
  keeping any other value in a statement temporary, so
  `String.words("the quick fox")`, `String.words(line)`, `area(box)`
  and `largest[Int](numbers)` read plainly and none copies. It is not
  limited to the receiver: any parameter a function only reads says
  so, and the compiler checks it is only read (`E082`). The bare
  `self` stays `ref T`; `Standard`'s reading methods take `self:
  readonly T`. The `String.repeating` rename is still open.

- **Where:** ch. 8 (`"...".words()` needs a `String` variable first),
  ch. 17 (`"#".repeat(n)` became `String.repeating("#", n)`).
- **Declined:** `"...".words()` is not the style to encourage; the
  static form `String.words("...")` reads better. No literal default
  types. Also declined: by-value receivers (`self: String`), since
  `line.words()` would copy the string where nothing says so, and
  `String.words(ref "...")`, which reads badly.
- **Today:** the two call forms treat the receiver differently. The
  dot form borrows it implicitly, and takes a value that is not a place
  as a temporary: `line.words()` and `make().words()` both work. The
  static form wants a written `ref`: `String.words(ref line)` works,
  `String.words(line)` is `E010 "expected ref Standard.String, found
  Standard.String"`, and a literal has no `ref` at all.
- **Plan (proposed):** a static call's receiver is checked as the dot
  form's is. When `Type.method(first, …)` names a method whose first
  parameter is the bare `self` receiver (`ref T`), `first` is checked
  against `T` and borrowed as `method_call` borrows a receiver: a place
  by its address, any other value (a literal converted to `T`, a call's
  result) in a statement temporary. So `String.words("the quick fox")`,
  `String.words(line)` and `line.words()` all read plainly, none
  copies, and the static form is just the dot form written the other
  way round. A `ref T` value is still accepted, so `String.words(ref
  line)` keeps working.
  - The rule is limited to the receiver, which is already the one
    argument whose `ref` is never written; every other `ref` argument
    stays explicit.
  - The ownership pass sees the same borrow as for `line.words()`
    (`RefOf` of the place), so nothing new there.
  - Rename `String.repeating` to `String.repeat`.

### 24. No `Character` literal

- **Where:** ch. 8, where characters are `Character` but `'z'` is a
  `Scalar`.
- **Plan:** add `@conversion: function (from: Scalar) Character` (one
  scalar is always one cluster's worth of text), so `'z' as Character`
  and an expected `Character` slot work. A multi-scalar cluster literal
  (`'é'` written decomposed) can follow if it comes up.

### 35. String escapes are only `\"`, `\\`, `\n` and `\xHH`

- **Where:** the book avoided tabs; `"a\tb"` is `E000 invalid escape`.
- **Plan:** add `\t`, `\r`, `\0`, `\'` and `\u{H…}` (a scalar, written
  as its UTF-8 bytes; a surrogate or a value past U+10FFFF is `E000`)
  to `Lexer::escape`, the same set in character literals, and
  `SPEC.md` §2. The run-test `stdin-raw:` escapes already have this
  set, so the two would agree.

### 36. Integers have no and, or, xor or shifts

- **Done** (2026-11-08): `Bits8`–`Bits64`. `and`, `or` and `not` are
  keywords, so the methods are `union`, `intersection`, `difference`,
  `toggle` and `invert`, plus `contains`/`intersects` and `ZERO`/`ALL`;
  counts, shift amounts and bit indices are `Int`.

- **Where:** appendix A; the book had no way to show bit flags.
- **Decided:** `Int` is a number, and a number has no bits to operate
  on, so it gets no bitwise operations, and its existing bit methods
  (`count_ones`, `count_zeros`, `leading_ones`, `leading_zeros`,
  `trailing_ones`, `trailing_zeros`, `reverse_bits`, `rotate_left`,
  `rotate_right`, `swap_bytes`) move off every integer type. Only
  `tests/standard/src/Integers/bits.lilac` uses them outside the
  generated files, so the move is cheap.
- **Plan:** fixed-width bits types `Bits8`, `Bits16`, `Bits32`,
  `Bits64`, generated by `scripts/numeric_types.pl` beside the
  integers, each holding an unsigned bit container:
  - Methods named for what they do: `and`, `or`, `xor`, `not`,
    `shift_left(n)`, `shift_right(n)` (always logical: bits have no
    sign; a count past the width panics in Debug), the ten methods
    above, and `get(i)`/`set(i)`/`clear(i)` for single bits. Every one
    is a `=>` taking `self` by value, so masks are constants:
    `READABLE: Bits8 => Bits8.bit(0)`.
  - Literals by `@conversion` from the container, so
    `flags: Bits8 = 0b0000_0101`, and `==` by bits (no `@eql`).
  - Exact conversions to and from the same-width unsigned and signed
    integers (`Uint32.to_bits()`, `Int32.to_bits()`,
    `Bits32.to_uint32()`, `to_int32()`), and `Int.to_bits()` to
    `Bits64`. The width belongs in the type because shifts, rotations,
    `not` and the counts all depend on it.
  - Operators (`&`, `|`, `^`, `<<`) are left out: the language has no
    such operators or hooks, and the methods read clearly enough for
    code that does bit work. They can come later through new hooks if
    that code shows otherwise.
  - Not chosen: a namespace of functions (`Bits.and(a, b)`) would need
    a generic per operation over every integer type, so it waits on
    inference (item 11) and still puts bit operations on numbers;
    `BitBuffer[N]` needs numbers as type arguments, which the language
    lacks. An arbitrary-length bit set is a different thing: a
    `Collections.BitSet` over a `List[Bits64]`, later and separate.

## Control flow and failures

### 11. Generic arguments are never inferred

- **Where:** ch. 10 onward: `largest[Int](ref numbers)`,
  `expect_equal[Int](found.get_count(), 1)`, `keep[Int](ref numbers,
  ref is_even)`.
- **What:** every generic call spells its types, which the arguments
  already say. `E044` is a common beginner error.
- **Plan:** infer a generic function's arguments from its call's
  argument types when the brackets are left out: unify each parameter's
  declared type (with the function's own parameters as unknowns) with
  the checked argument's type, left to right, with no conversions (as
  operator lookup); a parameter no argument fixes is still `E044`,
  listing which. Literal arguments take the parameter's type only after
  another argument fixed it. Static functions of a generic type
  (`List[Int].new()`) keep their brackets; the expected type could fill
  those later.

### 19. No short way to pass a failure on

- **Where:** ch. 9 and 12: every forwarding guard is three lines:
  ```lilac
  contents: String = read_file(config.path) else -> why: Error {
      error = why
      fail
  }
  ```
- **Plan:** `else fail` as a guard's whole `else`: allowed when the
  call's failure outs have the same types, in order, as the enclosing
  function's; it sets each failure out from the call's and fails. A
  mismatch is `E062` with both lists shown. No new keyword, and the long
  form stays for adding context (`error = .Wrapped(why)`).

### 20. Guards only on declarations; no capture `if` value

- **Where:** ch. 14 (a guard that set a default didn't leave: `E059`),
  ch. 18 (`roll = (…).to_int() else {…}` is a parse error, so it needs a
  `face` temporary).
- **Plan:** two parts. (a) Allow a guard on an assignment, `x = f()
  else { … }`, with the same must-leave rule, since a declaration guard
  is just that with a new local. (b) Allow captures in `if` values: `n:
  Int = if Int.parse(text) -> v: Int then v else 0`. The capture's
  scope is the `then` value; typeck already handles capture `if`
  statements and `if` values separately (`check_if`, `check_if_value`),
  so this joins them. Together they cover "use a default on failure"
  without a new form.

### 21. A `match` value needs `else` even when it names every variant

- **Where:** ch. 6.
- **What:** the ownership pass already knows "a `match` naming every
  variant has no `else` path", but a `match` used as a value still
  demands an `else`. Statement `match`es are silently partial, which is
  intended.
- **Plan:** in `check_match_value`, accept a `match` with no `else`
  when its arms name every variant of the scrutinee's either; otherwise
  keep the error, listing the missing variants. For statement matches,
  no warning (no noisy warnings), but an editor code action "add the
  missing arms" on the `match` keyword.

### 31. `Process.exit` isn't known never to return

- **Where:** ch. 12: `Process.exit(0x1)` in a guard must be followed by
  `return`, and the book explains why.
- **Plan:** a `never` out list: `exit: function (code: Int32) never`.
  Typeck treats a call to such a function like `@panic` (a value of any
  expected type; `Checker::call_value`), the ownership pass ends the
  path, and lowering follows the call with `unreachable`. A body that
  can reach its end is `E065`-style ("a `never` function returns").
  `Os.exit`, `Process.exit` and the platform `@exit` hook take it.

### 37. `return` takes no value; unnamed outs need `=>`

- **Where:** ch. 18 (`roll_die` had to name its out), and every block
  function with one out.
- **What:** `function () Int { … return x }` is `E001 "return takes no
  arguments"`, so an unnamed out can only come from a `=>` body.
  Beginners from any other language write `return x` first.
- **Declined:** `return` stays valueless. A value after `return` would
  make parsing ambiguous without semicolons (is the next line its
  value?), and named outs make signatures more descriptive. What is
  left is teaching: the E001 help should show the named-out form
  (`roll: function () value: Int { … value = x; return }`) and the
  `=>` form, and the book already explains named outs in chapter 3.

## Ownership and references

### 17. `Box` can't be looked into

- **Where:** ch. 15: the linked list's `sum` takes the list by value
  and destroys it, because `Box` offers only `new` and `into_inner`.
- **Plan:** add `value: function (self) ref T` (like `Shared.value()`)
  and `set`. The ownership rules already make a `ref` from a method a
  borrow of the box.

### 18. Dangling `ref`s aren't caught

- **Where:** ch. 4 and 15 warn that returning a `ref` to a local
  compiles.
- **Declined:** a `ref` is the language's pointer and is meant to be
  sharp; guard rails on it would get in the way of low-level code.
  Safety comes from the structures built over refs (views, `Box`,
  `Shared`, scoped structures and `E080`). The book's warnings stay,
  and steer beginners to those structures instead.

### 38. A `ref` variable writes or rebinds, passes or reads, by type

- **Done** (2026-11-09), as planned (`Checker::implicit_deref`,
  `TypeRef::from_param` for the generic rule). Where it ended up:
  every named reference reads through, calls and intrinsics' `ref`
  results included, so `ref @array_at(ref a, i)` and `ref
  @byte_buffer_ptr(s)` pass or hold one. A readonly local is set the
  same way (`held: readonly T = ref x`). A generic argument is never a
  reference (`E010`, added 2026-11-09 after `List[ref X]` overran its
  heap slots: `ref T` collapsed onto a `T` of `ref X`, so `@write` wrote
  a whole `X` where `@size_of(T)` bytes were allocated). This replaced
  `TypeRef::from_param`. Wrap the reference in a structure, or own the
  value through `Shared`. C handles
  (`ref SDL_Window`, an empty structure) get no exemption: the
  bindings stay C-shaped and write `ref` at each call, and a
  Lilac-flavoured wrapper (`Window: structure { handle: ref
  SDL_Window }`) hides the reference, so users copy and pass the
  wrapper as a value.
- **Where:** found while checking ch. 13's swap: `slot = numbers.get(1)`
  makes `slot` point at item 1 (a rebinding), while `slot = 20` writes
  through it. `items.get(j - 1) = items.get(j)` writes, because the
  left side is a call. Arguments do the same: with `r: ref Int`,
  `bump(r)` passes the reference (the parameter is `ref Int`) while
  `twice(r)` passes the number, and `bump(ref r)` is `E010 "cannot
  take ref of a reference"`.
- **What:** one spelling, two meanings, chosen by the types around it.
  A beginner copying a value between list items through a `ref`
  silently gets a rebinding, and a reader can't tell from `f(r)`
  whether `f` may change what `r` points at.
- **Plan (decided):** a `ref` variable stands for what it points at in
  every use, and the reference itself is reached only by writing `ref`:
  - Reads: `r + 3`, `twice(r)`, `$"{r}"`, `r.method()` use the value
    `r` points at (as today).
  - Arguments: `bump(ref r)` passes the reference `r` holds, even
    though `r` is already a reference; `bump(r)` is `E010` "expected
    `ref Int`, found `Int`" with a fix inserting `ref`, exactly as for
    an ordinary `Int` variable. So a call site always shows which
    arguments it lends.
  - Assignment: `slot = numbers.get(0)` reads the item and writes it
    where `slot` points; `slot = ref numbers.get(0)` rebinds `slot`.
  - Declarations: `slot: ref Int = ref numbers.get(0)`. Without `ref`
    it is `E010` "a `ref` variable is set with `ref`", with the fix,
    since there is nowhere yet to write the value.
  - Structure literals and outs follow arguments and assignment:
    `Visitor { log = ref log }`, `out = ref place`.

  `ref` of a place is the place's address, and the address of a
  `ref` variable's place is the reference it holds, so `ref r` never
  makes a double reference (still invalid); it is simply `r` taken as
  a reference. "Variable" covers locals and parameters, and the same
  reading applies to a `ref` field (`ref self.log` to pass it on).

  Not covered: opaque references (`ref unknown`, `ref function (…)`),
  which never dereference, so the variable is the reference and is
  passed bare as today. A generic parameter is never a reference (see
  above), so generic code needs no rule of its own.

  Migrate `lib`, `tests` and `examples` first (see the implementation
  plan, step 4.1); `tests/language` checks every form.

### 12. Every local can be reassigned

- **Where:** ch. 3 says so, with no way to state that a value is fixed.
- **Plan:** a local declared with `=>` is fixed: `limit: Int => 4`,
  matching what `=>` already means for constants and one-expression
  bodies. Assigning to it is `E063`-like ("`limit` is fixed"). No
  warning for locals that could be fixed; an editor hint at most.

## The standard library

### 4. No `Random`

- **Where:** ch. 2's guessing game uses `Os.fill_random(ref random as
  ref unknown, @size_of(Uint))`, `ref unknown` in chapter 2.
- **Plan:** `Standard.Random`: a `Random` generator (wyrand, as used by
  `Hash.Wyhash`'s family, seeded from `Os.fill_random`), with
  `Random.new()`, `Random.seeded(seed)`, `int_in(range: Range)`,
  `float()`, `bool()`, `shuffle[T](ref List[T])` and `pick`. Plus a
  global convenience `random_int(from, to)` over a lazily seeded
  thread-local... until thread-locals exist, a `Sync.Mutex[Optional[Random]]`
  global like standard output's. Chapter 2 then reads
  `secret: Int = Random.int_in(Range.of(1, 101))`.

### 5. `Process.exit` takes a raw `@bit32`

- **Where:** ch. 9 and 12: `Process.exit(0x1)`.
- **Plan:** `exit: function (code: Int32) never` (item 31). A literal
  already converts to `Int32`, so `Process.exit(1)` reads naturally.

### 6. No command-line arguments

- **Where:** ch. 12's search tool asks questions with `ask` instead of
  `seek to poem.txt`, and the chapter apologizes.
- **What:** `Os` stores `argument_count`/`argument_vector` (Linux and
  macOS), but nothing portable reads them, and native Windows passes no
  arguments to the entry.
- **Plan:** `Process.arguments() -> List[String]` (and an allocation-free
  `ArgumentView`). On Windows, read `GetCommandLineW` (add it to
  `toolchain/` stubs and `Os.Windows`) and split it by the documented
  `CommandLineToArgvW` rules in Lilac, converting UTF-16 to UTF-8;
  elsewhere, read the stored vector. `lilac test` keeps using
  `LILAC_TEST`. Then rewrite ch. 12 to take arguments, as the Rust
  book's `minigrep` does.

### 7. `Map`: no iteration, no `Int` keys, typos

- **Where:** ch. 8 lists two "limits to know about today".
- **Plan (agreed):**
  - Iteration: `Map.view()` returning a scoped `MapView[K, V]` whose
    `next` gives a `MapEntry[K, V]` (`ref K`, `ref V`), plus `keys()`
    and `values()`; `Set.view()` likewise. Same checked-count design as
    `MemoryView`.
  - Hashing: `Map` hashes a key with its `hash` method when it has one
    (`@has_method(K, hash, function (ref K) @bit64)`, a member test, so
    the branch is constant per instance), and otherwise runs
    `Hash.Wyhash` over the key's bytes. Every plain type (`Int`,
    `Scalar`, `Bool`, a structure of those) then works as a key with no
    code. This is sound because a type without an `@eql` compares by
    its bytes, so equal keys hash equally. A type *with* an `@eql`
    (`String` compares by canonical equivalence) must bring a `hash`
    that agrees with it, so the fallback is guarded: a key with an
    `@eql` hook (`@has_hook(@eql, function (ref K, ref K) Bool)`) and no
    `hash` is a `@compile_error` naming the missing method, reported
    through `E042` at the user's `Map[…]`.
  - Typos in `Collections/map.lilac`: `MAX_OCCUPENCY` and
    `get_occupency` (occupancy), and the assert message "Dictionary's
    can only reserve" (Maps can only reserve).
  - The `E042` for a missing `hash` names "type `Standard.Int,
    Standard.Empty`" for `Set[Int]`'s inner `Map`; show the generic
    arguments as `Map[Int, Empty]` (`Checker::show` of the instance,
    not the argument list).

### 8. No `for`, and walking a list needs `Standard.Memory`

- **Where:** ch. 8 onward: every loop over a list is
  `view: MemoryView[T] = items.view()` then `loop if view.next() ->
  item: T`, plus `using Standard.Memory`; counting loops are a variable,
  a `loop if` and `i += 1`.
- **Declined:** a `for` loop. `loop if view.next() -> item: T` is the
  one way to walk anything, and it stays that way.
- **Plan (library only):** make that form shorter to reach.
  Re-export `MemoryView` from `Standard.Collections` (or give
  `List.view()`'s type an alias there) so walking a list needs no
  `using Standard.Memory`. Give `Range` a `view()` returning a scoped
  `RangeView` with a failing `next`, so a counting loop is
  `numbers: RangeView = Range.of(0, 10).view()` then
  `loop if numbers.next() -> i: Int`. Map iteration is item 7.

### 13. Naming: `unwrap_or_panic`, `Result`, `pop` vs `get`

- **Where:** ch. 6 and 8.
- **What:** `Optional.unwrap_or_panic` (and the missing space in its
  `function(self…)`), `Result` has `is_ok` but no `is_error`, `pop`
  returns an `Optional` while `get`/`first` fail.
- **Plan:** rename to `get_or_panic` (matching `get`), add
  `Result.is_error`, `Result.get_error`, `Optional.get_or(default)`;
  make `List.pop` a failing call like `get`, so `loop if list.pop() ->
  item: T` reads like the rest (ch. 16 writes `threads.pop().get()`).

### 25. Threads take `ref unknown`

- **Where:** ch. 16, all of it: `Os.spawn(ref add_up, job as ref
  unknown).get()`, the unchecked `argument as ref Job` cast, the
  unchecked "join before touching the data" rule, and `Os.join`'s
  ignored result.
- **Plan:** covered by `docs/threads-plan.md` (`Standard.Threads`,
  `Thread[Job].start(job)` and `join` handing the job back, with unsafe
  sharing a compile error). Once it lands, rewrite ch. 16 over it and
  keep `Os.spawn` for chapter 18's low-level tour.

### 26. No `lilac run`

- **Where:** ch. 1 onward: every program is `lilac build` then
  `build/debug/name`, and the path differs per OS and mode.
- **Plan:** `lilac run [<file-or-dir>] [build flags] [-- program args]`
  in `lilac-cli`: `build::build`, then run the executable with standard
  streams inherited and exit with its code. Rewrite the book's commands
  to use it.

### 28. No case mapping

- **Where:** ch. 12: the search tool's `lowercase` handles A to Z by
  adding 32 through `Scalar.from(… + 32) else { @panic }`.
- **Plan:** generate `UnicodeData.txt` simple case mappings and
  `SpecialCasing.txt` into `Unicode/tables.lilac` (`gen_tables.py`), and
  add `Scalar.to_lowercase`/`to_uppercase` (simple), and
  `String.lowercased()`/`uppercased()` (full, so `ß` becomes `SS`) and
  `case_folded()`. Then ch. 12 drops its helper.

### 29. `List` lacks everyday helpers

- **Where:** ch. 13 writes an insertion sort ("`List` has no `sort`
  yet"); ch. 8 and 12 write `contains` loops.
- **What:** `List` has `add`, `insert`, `pop`, `remove`, ranges and
  views, but no `sort`, `contains`, `index_of`, `clear`, `reverse` or
  `first`/`last`.
- **Plan:** add `clear`, `reverse`, `first`, `last`; `contains` and
  `index_of` for `T`s with `==` (via `@has_hook(@eql, …)`, else bit
  equality); `sort` for `T`s with `<` and `sort_by(ref function (ref T,
  ref T) Bool)`, a stable merge sort. Map/filter wait for closures or a
  context form like ch. 13's `keep_with`.

### 30. Tests can't expect a panic or just fail

- **Where:** ch. 11: no should-panic tests; failing a test by hand is
  `expect_with(false, "message")`.
- **Plan:** `Testing.fail(message: Format) never`. For panics,
  `Testing.expect_panic(message: Format)` called first in a test: it
  prints a marker line to standard error, and `lilac test` (which runs
  each test in its own process already) counts a test that printed the
  marker and exited 101 with that panic message as passed. No new
  syntax.

### 32. `List.new()` can't be a global's value

- **Where:** ch. 16: a `Mutex[List[String]]` can't be a global, so the
  log lives in `main` and travels by `ref`.
- **What:** `List.new` calls `Heap.get_default_allocator()`, which reads
  a global set at run time, so it isn't constant (`E038`).
- **Plan:** let `List`, `String` and `Map` hold an `Optional[Allocator]`
  that `.None` means "the default allocator", looked up at the first
  allocation. `new` then has a `=>` body and builds in place in a global
  initializer (`eval_built`), as `Mutex.new` does.

### 16. The project template has no global usings

- **Where:** ch. 1, 7 and 8: every file starts `using Standard`,
  `using Standard.Io` and often `using Standard.Collections`, and
  ch. 12 shows how to add `usings` to `lilac.toml` by hand.
- **Plan (agreed):** in `templates/project/lilac.toml`, set `usings =
  ["Standard", "Standard.Io", "Standard.Collections"]` (with the
  comment that explains it), and update `settings_tests::the_template_*`
  if they pin the default. The book's chapter 1 then shows a
  `main.lilac` without usings, and chapter 7 explains them as what the
  template set up.

### 10. `Debug.assert` reads oddly

- **Where:** found in `lib/Standard/Debug`, not used in the book:
  `assert(condition: Bool, expected: Bool, format: Format)`, called as
  `assert(Int.is_power_of_two(capacity), true, "…")`.
- **Plan:** `assert(condition: Bool, message: Format)`, Debug-only (a
  constant `@builtin.Build.mode` test, so Release drops it), panicking
  with "assertion failed: <message>". Then mention it in ch. 9.

### 9. `0 - x` in the canvas example

- **Where:** `examples/terminal/canvas/src/main.lilac:61-62` write
  `self.dx = 0 - self.dx`. `-self.dx` works today (ch. 17 uses it).
- **Plan:** replace with `-self.dx`. Cleanup only.

## Messages and tooling

### 14. Struct literals use `=`, declarations `:`

- **Where:** ch. 5: `Point { x = 1, y = 2 }` but `x: Int` in the
  declaration. Writing `Point { x: 1 }` gives a cascade of `E001`s.
- **Decided:** the syntax stays. `x: T { … }` is a shorthand so the
  type isn't written twice, not inference; `Point { x = 1 }` sets a
  field, and `x: 1` is no declaration at all, so it stays an error.
- **Plan:** make that error one good `E001` instead of a cascade: in a
  structure literal, `name :` reports "a field's value is written
  `x = 1`" with the fix replacing `:` by `=`, then parses the value as
  if `=` were there, so the rest of the file is read normally. Ch. 5
  states the rule in one line.

### 15. A missing `using` suggests the wrong name

- **Where:** ch. 7: `List[Int]` without `using Standard.Collections` is
  `E023 unknown type` with "did you mean `Uint`?".
- **Plan:** before the did-you-mean, look the name up in every loaded
  namespace (`Resolved` already has them); when one or more define it,
  say "`List` is in `Standard.Collections`" and offer the fix "add
  `using Standard.Collections`", inserted after the file's last `using`
  (or at the top). That insertion has a well-defined place, so it needs
  no formatter. Fall back to the did-you-mean otherwise. Same for
  `E021` on values.

### 27. `E022` says "struct literal"

- **Where:** appendix B: "struct literal missing field `y` of `P`".
- **Plan:** "structure literal", and grep the diagnostics for other
  `struct`/`enum`/`object` wording left from before the keywords
  changed.

### 34. Top-level conditional arms aren't checked

- **Where:** ch. 18: a typo in a function body's dead `match` arm is
  caught, but a typo in a top-level `if @builtin.Target.os == .Windows
  { … } else { … }` arm not built is not.
- **What:** the driver splices only the live arm in before resolution
  (`lilac-driver/src/conditional.rs`), so the others are never resolved
  or checked. That breaks "check every arm" and means Windows-only
  breakage shows up only on Linux CI.
- **Plan:** after the real compile, check each dead top-level arm as
  its own unit: resolve and typecheck the program with that arm spliced
  in instead, with diagnostics only, no lowering, in the same session
  (`check` stops after typeck). Costs a typecheck per dead arm, so for
  `Standard.Os` (three OS arms) cache by arm, and run it in `lilac
  check`, `lilac test` and the editor, not in every `build`. Report the
  dead arm's errors with a note "in the arm for `.Linux`".
