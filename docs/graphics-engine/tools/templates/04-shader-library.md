# 4. Loading, setting and running shaders

The last chapter turned a file into code and a layout. This one turns that
into something a pass uses: a library that loads each shader once,
`ShaderParameters` that hold one use's values, the code that records the
work, and two things that make a shader system pleasant over the long run.
In development you want to save a file and see the result without
restarting. And in the shipped game you don't want to carry a 30 MB
compiler, or wait for it.

Both come out of the same design. A `CompiledShader` is plain data, so it
can be produced by compiling or by reading a file, and the rest of the
engine can't tell which happened.

| | Debug build | Release build |
| --- | --- | --- |
| Where shaders come from | Compiled from `shaders/*.slang` at start-up, and cooked into `assets/shaders` | Read from `assets/shaders/*.shader` |
| Needs Slang | Yes | No: it's not even linked |
| Hot reload | Yes | No |
| A broken shader | Runs as the error shader, magenta, until it is fixed | Stops the program |

## One constant decides

<<< src/Waffle/Shaders/library.lilac#uses >>>

`LIVE_SHADERS` is a `=>` constant over `@builtin.Build.mode`, and that's enough
to remove Slang from a Release build. Lilac lowers only the live arm of an `if`
on a constant, so the Release program has no call to `compile_shader`, dead
code removal drops the Slang externs, and the linker never adds an import for
`slang.dll`. No conditional compilation and no separate build configuration
were needed. Every arm is still type-checked, so a Release-only path can't rot.

`ShaderSettings` says what a mistake in Lilac's use of a shader does. By
default a game reports each once and carries on, the way Unity does, and a
test panics, because a test that passes over a mistake proves nothing.

## Shaders and the library

The library is handed its device by the engine, which lives at Waffle's
root. A `private` member reaches only its own namespace and those below, so
code in `Waffle.Shaders` cannot see the engine's private fields. The engine
passes the device in a type of the root instead, private too, which a game
cannot name:

<<< src/Waffle/tools.lilac#device >>>

A `Shader` is one loaded shader, shared: the library and every
`ShaderParameters` of it hold the same `ShaderEntry`. A reload replaces
what the entry holds, and everyone sees the new code at once.

<<< src/Waffle/Shaders/library.lilac#shaders >>>

<<< src/Waffle/Shaders/library.lilac#library >>>

A shader that doesn't compile still loads in Debug. It runs as the error
shader, a dispatch that writes magenta or a draw that covers its targets in
it, so a typo never ends the session, and it compiles again as soon as its
file changes.

## Reloading

Once per 300 ms, a Debug build looks at modification times. This polls the
disk, and it does so because it's simpler than a file-watching library and
costs a few `stat` calls a frame. Slang lists every file a compile read,
imported modules included, so an edit to a module recompiles exactly the
shaders that import it.

<<< src/Waffle/Shaders/library.lilac#reload >>>

If a recompile fails, the library prints why and **keeps the running
version**. You fix it and save again. A compile that succeeds is cooked
again at once, so the cooked files are never older than the shaders.

<<< src/Waffle/Shaders/library.lilac#loading >>>

## Making the SDL objects

SDL wants to know how many of each kind of resource a stage has, and that's
exactly what the slot plan counted. Filling these in by hand is the classic
place for a mismatch, and here there's no hand involved.

<<< src/Waffle/Shaders/library.lilac#install >>>

The samplers come from a `Map` keyed by their settings, so the whole engine
has a handful of them however many textures it binds.

<<< src/Waffle/Shaders/library.lilac#helpers >>>

## Setting values

`ShaderParameters` is one use of a shader: the values and bindings for one
dispatch or draw. A pass that runs one shader twice with different values
keeps two. (Unity calls these a shader and a material. This engine already
uses "material" for surfaces, hence the name.)

<<< src/Waffle/Shaders/parameters.lilac#parameters >>>

Values are kept between frames, which is the behaviour of `glUniform`, and
most passes only set what changes. The common shapes have a setter each,
one per `Math` type, as Unity's `SetFloat` and `SetVector` are. Lilac never
infers a generic method's arguments, so `set_float("density", d)` is
shorter than `set[Float32]("density", d)`, which works too.

<<< src/Waffle/Shaders/parameters.lilac#values >>>

Textures take no sampler, since the declaration chose it. A texture's kind
must match the declaration, a written texture's format too, and a buffer's
element type is checked against the shader the first time that type is
bound to that name.

<<< src/Waffle/Shaders/parameters.lilac#resources >>>

## Recording

Nothing above touches the GPU. The work is recorded into a command buffer
by a `Recorder`, which is the only code in Waffle that begins or ends a
pass. Each request opens the SDL pass it needs: a dispatch gets a compute
pass of its own, draws on the same targets share a render pass, and copies
share a copy pass. Chapter 8's `Frame` records through one, and so does
the work the engine does once at start-up.

First what a draw draws into. A `DrawTargets` lists color textures, in the
order of the fragment shader's outputs, and a depth texture or none:

<<< src/Waffle/draw_targets.lilac >>>

<<< src/Waffle/recorder.lilac >>>

The `Recorder`'s fields are plain, not `private`, and the structure itself
is in a top-level `private` block, so all of Waffle uses it and a game
cannot name it. `ShaderParameters.record_dispatch` and `record_draw` are
public, and take one. A game sees the methods and cannot call them: it
has no recorder to give, and it dispatches through a `Frame` instead.

<<< src/Waffle/Shaders/parameters.lilac#running >>>

The thread-group size comes from reflection, so callers speak in texels and
a shader can change `numthreads` freely.

## Pipelines

A graphics pipeline fixes the formats of the targets it draws into, which
the shader never states. So a shader makes one the first time it draws into
a set of formats, and keeps it in a `Map` keyed by them.

<<< src/Waffle/Shaders/pipelines.lilac >>>

## How values are written

The private half finds names and writes bytes. Each value is written at the
offset reflection gave, so the shader's packing rules (std140, std430,
Metal's) never reach Lilac. `write` is where the shape is compared with the
shader's, which is why the messages can be so specific.

<<< src/Waffle/Shaders/parameters.lilac#writing >>>

After a reload, the parameters notice the new layout at their next use, by
the entry's generation number, and move their values and bindings across by
name. A value whose shape changed starts unset, and a name that is gone is
reported. `check_ready` runs its loops until everything is set and bound,
and then a single flag makes it free.

<<< src/Waffle/Shaders/parameters.lilac#reloads >>>

<<< src/Waffle/Shaders/parameters.lilac#binding >>>

<<< src/Waffle/Shaders/parameters.lilac#error-shader >>>

## Storage buffers: no layout to write

A uniform buffer is laid out by `ShaderParameters`, byte by byte. A storage
buffer is different. It holds thousands of elements, written by Lilac as a
`List` of a structure, so the structure has to match what the shader
declares. How do we check that without a code generator, or a hand-written
description of every structure?

The compiler can say how it laid a type out. `@layout_count(T)` is how many
scalars `T` holds, and `@layout_path`, `@layout_offset`, `@layout_size` and
`@layout_scalar` describe each one: `p1.y`, at byte 12, 4 bytes, a
`@fbit32`. Reflection gave the shader's side as `Leaf`s. So the check walks
both lists together:

<<< src/Waffle/Shaders/parameters.lilac#layout-check >>>

A Lilac structure is the C struct with its fields in order, and Slang's
`StructuredBuffer` packs the same way, with one exception the message
names: a `float3` is aligned to 16 bytes. `type_marker[T]` gives each type
an identity, the address of a function per instance, so each buffer is
checked once per Lilac type, not per bind.

## Cooked files

The format is as boring as possible: little-endian 32-bit words, and
length-prefixed bytes.

<<< src/Waffle/Shaders/cook.lilac#bytes >>>

<<< src/Waffle/Shaders/cook.lilac#cooking >>>

Bump `COOKED_VERSION` whenever the format changes, so that an old file gives a
clear error instead of nonsense.

A cooked shader carries both targets' code and its full layout, so a
Release build still has every name, and every check in this chapter still
runs. The by-name API is exactly the same code. The pictures from Release
and Debug builds come out **byte-identical**, so there's no second code
path to go wrong.

## Try it

The engine calls `reload_changed` every frame (chapter 15). With a game
running in Debug, edit a shader's maths and save. In under a second the
console prints `reloaded Fog` and the picture changes. Then break the shader
with a typo, save again, and notice that the picture stays as it was while
the console shows Slang's error.
