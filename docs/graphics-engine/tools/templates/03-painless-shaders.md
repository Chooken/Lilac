# 3. Painless shaders

The worst bugs in graphics code are the ones with no error message. You add a
`float` to a shader's parameters, forget to change the structure on the CPU
side, and every value after it is off by four bytes. You bind a buffer to
slot 2 when the shader moved it to slot 3. You forget to set one parameter and
it quietly reads as zero. The picture is just wrong, or black, and nothing
says why.

This engine has 22 shaders, and none of them, and no Lilac code either,
says where anything goes. A shader is one `.slang` file. Its declarations
go in any order and in any module it imports, and the engine works out every
binding for every backend. Lilac sets values by name, in the style of
OpenGL's `glUniform`:

```lilac
fog: ShaderParameters = tools.shader("Fog")
fog.set_float("density", 0.0009)
fog.set_vector2("camera", view.camera)
frame.read(ref fog, "color")
fog.image("output", target)
frame.dispatch(ref fog, width, height, 1)
```

There are no slot numbers, offsets or padding anywhere. If you get something
wrong, the engine tells you what, once:

```text
shader: Fog: has no `densty`; did you mean `density`? It declares: params.camera params.half_view ...
shader: Fog: `density` is a float in the shader, not a float2
shader: Fog: nothing has set `params.phase`
shader: Sprite: `instances`: the shader's field `p2` is `p1` in Lilac; the fields must have the shader's names, in its order
shader: Cascade: `output` is declared with another [format] than this texture has
```

These are found when the program first runs, not when it compiles. That's
the trade you make for not having a code generator, and in practice it costs
nothing: every shader in a frame is used in the first frame, so all these
messages appear within a second of pressing run. In exchange, adding a
parameter means adding one line to the shader and one `set`, and shaders
can be edited while the game is running. A mistake does not stop the game:
the draw or dispatch it spoils is skipped, and the message says why. Under
`lilac test` each one panics instead, so a test cannot pass over one.

All of this rests on Slang's reflection API, which tells you, for a compiled
shader, every parameter's name, type, offset and binding. This chapter turns
a file into code SDL can run. The next one loads it, sets its values and
runs it.

## What a shader looks like

A shader is a file in `shaders/`, and its name is the file's without
`.slang`. Here is the fog, with its body left out:

```slang
// Illustration: the declarations of shaders/Fog.slang.
import engine;
import rc;

struct FogParams {
    float2 camera;
    float density;
    // ...
};

ConstantBuffer<FogParams> params;
Sampler2D<float4> color;
[Linear] Sampler2D<float> sun;
[format("rgba16f")] RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void fog(uint3 id : SV_DispatchThreadID) {
    // ...
}
```

The rules:

- **A file is one shader:** one `[shader("compute")]` entry point, or one
  `[shader("vertex")]` and one `[shader("fragment")]`. The entry points are
  found by those attributes, whatever they are called, except Metal's
  keywords `vertex`, `fragment` and `kernel`. A module with no entry point
  is a library to `import`, not a shader.
- **Declare values as you like:** a `ConstantBuffer`'s fields, nested
  structures included (`params.camera`), or loose `uniform`s. Each is set by
  its full path, or by its last name alone (`camera`) when only one value
  ends in it. Not as an entry point's `uniform` parameter, though: Slang puts
  those in push constants on Vulkan, which SDL does not use.
- **Use `Sampler2D`, not separate textures and samplers.** SDL_GPU binds them
  as a pair. The sampler is set by the declaration: nearest and clamped
  unless it says `[Linear]`, `[Repeat]` or `[Mirror]`.
- **State the format of every `RWTexture2D`**, as `[format("rgba16f")]`.
  Reflection reads it, and binding a texture of another format is refused.
- **Compute shaders read textures as `Sampler2D`s.** A read-only storage
  texture would need a different access on Metal than Slang writes.
- **No matrices.** Their layout rules differ between backends. Write them
  as `float4` rows, or better, avoid them: this engine has none, because a
  2D engine doesn't need them.
- **Don't pad.** A `float3` followed by a `float` is fine, because each is
  placed at its reflected offset.

The attributes are declared once, in a module every shader imports, so
Slang checks their spelling like any other declaration:

<<< shaders/engine.slang >>>

`[Default(x)]` is how a value gets one. Slang refuses an initializer on a
global `uniform`, and a value nothing sets and nothing defaults is a
mistake the engine reports.

## Talking about shapes

First, a vocabulary for both sides to agree on. A `ValueShape` is "float3" or
"int2", and `shape_of[T]` is the Lilac side of that at compile time. Passing
an unsuitable type to `set` is a compile error, so that part *is* caught by
the compiler.

<<< src/Waffle/Shaders/shape.lilac >>>

`@is_same` folds at compile time, per instance, and the arms it rules out
are never lowered, so `shape_of[Vector2]` compiles to a single assignment.
`@compile_error` only fires if it's reachable in a live instance, which makes
it the natural "this type isn't allowed" check.

The compiler collects every problem before stopping, because getting one
error per run is a slow way to fix four mistakes.

<<< src/Waffle/Shaders/problems.lilac >>>

## What reflection says

A shader's *layout* is what Lilac can set in it. A uniform buffer or a
resource is read by some stages and not others, and has a slot in each that
reads it:

<<< src/Waffle/Shaders/layout.lilac#slots >>>

A `Property` is one value: a loose `uniform` or a field, at an offset in one
of the shader's uniform buffers. Slang gathers the loose `uniform`s into a
buffer of its own, `globalParams`.

<<< src/Waffle/Shaders/layout.lilac#properties >>>

A `Resource` is a texture or a storage buffer, with its class, the four SDL
binds apart. A buffer's element is kept as a list of `Leaf`s, one per
scalar, which is what the next chapter checks a Lilac structure against.

<<< src/Waffle/Shaders/layout.lilac#resources >>>

Every name lookup goes through a `Map`. A property's full path is always a
name, and so is its last segment, unless two properties share it: then the
segment maps to `Ambiguous`, and the message lists the full paths to choose
from. A miss gets a did-you-mean by edit distance, as the compiler's own
messages do.

<<< src/Waffle/Shaders/layout.lilac#names >>>

A graphics shader's blending, depth and culling come from attributes on its
entry points, which is where Unity's ShaderLab keeps them too. The target
formats are not declared anywhere: the next chapter makes a pipeline the
first time a shader draws into a given set of formats.

<<< src/Waffle/Shaders/state.lilac >>>

## What a compile produces

Every shader is compiled for both of the engine's targets, SPIR-V and
Metal, so the cooked files of chapter 4 run on either. Each entry point's
code comes with the counts SDL must be told when it makes the shader.

<<< src/Waffle/Shaders/target.lilac >>>

## Asking Slang

`Slang`'s wrappers (`libraries/Slang`) are the only Slang this engine
names. A `CompileRequest` is move-only, and its reflection is a set of
scoped structures that borrow it, so a reflection outliving its request
does not compile.

<<< src/Waffle/Shaders/compile.lilac#uses >>>

A compile names no entry point. Slang finds the `[shader]` ones itself, and
gives each one's code. The SPIR-V compile is also the one whose warnings
are shown and whose dependency list is kept, since every target reads the
same files.

<<< src/Waffle/Shaders/compile.lilac#compiling >>>

The entry points come first. Anything but one compute entry, or one vertex
and one fragment, is an error that names what was found, and a vertex or
fragment entry's attributes fill in the graphics state.

<<< src/Waffle/Shaders/compile.lilac#entry-points >>>

Then every global parameter. A `ConstantBuffer` is a uniform buffer whose
fields are properties, under dotted names. A loose `uniform` is a property
of `globalParams`. A resource is classified by its shape and access.

<<< src/Waffle/Shaders/compile.lilac#parameters >>>

<<< src/Waffle/Shaders/compile.lilac#resources >>>

Each parameter also has a *place*: where Slang put it. On SPIR-V that is a
descriptor set and binding. On Metal it is a number per kind of binding
(texture, sampler, buffer), and a written texture counts as a texture and a
written buffer as a buffer, since Metal has no separate kind for them.

<<< src/Waffle/Shaders/compile.lilac#places >>>

## Where SDL_GPU wants things

Here's the awkward part. SDL_GPU doesn't let you choose descriptor sets or
numbers. Each kind of resource has a fixed home in each stage:

| Stage | SPIR-V (set: what) | MSL |
| --- | --- | --- |
| Compute | 0: sampled textures, then read-only storage buffers. 1: written textures, then written buffers. 2: uniform buffers | `[[texture]]`: sampled, then written textures. `[[buffer]]`: uniform, read-only storage, then written buffers |
| Vertex | 0: sampled textures, then storage buffers. 1: uniform buffers | `[[texture]]` and `[[sampler]]`: the sampled textures. `[[buffer]]`: uniform then storage buffers |
| Fragment | 2: as the vertex stage's set 0. 3: uniform buffers | As the vertex stage |

Slang, meanwhile, numbers parameters in declaration order. The usual fix is
to write `[[vk::binding(3, 2)]]` on every parameter of every shader, and
it's precisely the kind of hand-kept number this chapter is trying to get rid
of. The alternative is cheap once you have reflection: you know what each
parameter is, so you know where it has to go. So compile, then rewrite the
numbers in the code.

A stage binds only what it uses, so first find that out from the stage's
own code. In SPIR-V 1.4 and later, an entry point's `OpEntryPoint`
instruction lists every global the stage uses. In MSL, Slang writes every
binding into the entry function's signature. Then plan the slots, class by
class in reflection's order, and give each binding its new number.

<<< src/Waffle/Shaders/compile.lilac#stages >>>

`plan_slots` is where the table above becomes code. A resource that both
stages of a graphics shader read gets a slot in each, so the vertex stage
may bind `camera` at set 1 and the fragment stage at set 3, and
`ShaderParameters` pushes the same bytes to both.

<<< src/Waffle/Shaders/compile.lilac#plan >>>

`check_metal_numbers` is a belt with the braces. Every attribute in the
signature must have been mapped exactly once, and each kind's numbers must
run 0, 1, 2. Anything else would bind the wrong texture without a word, so
it is an internal error naming the shader.

## Patching SPIR-V

A SPIR-V module is a flat list of words: a five-word header, then
instructions, each starting with a word that holds its length in the high
16 bits and its opcode in the low 16. A resource's set and binding are
single words in `OpDecorate` instructions, so rewriting them is writing two
words per binding.

<<< src/Waffle/Shaders/spirv.lilac >>>

## Renumbering Metal

Slang's Metal output is text, and each binding is one parameter of the
entry function, such as `texture2d<float, access::sample> color_texture_1
[[texture(1)]]`. Renumbering is finding that function's signature, reading
each `[[kind(n)]]`, and writing all the new numbers in one pass, so that
no number is changed twice.

<<< src/Waffle/Shaders/msl.lilac >>>

Metal itself never ran on the machine this engine was written on. The
renumbering is checked by reading Slang's output back, which the tests do.

## Testing it

A shader compiles without a device, so its tests need no GPU. The first
test compiles every shader the finished engine has. Until the later
chapters add them it fails, once for each shader not yet written, which
makes it a to-do list. The second compiles a graphics shader in which every
kind of resource is used by one stage, by the other, and by both, then
reads the patched SPIR-V decorations and the renumbered Metal signature
back.

<<< src/Waffle/Shaders/shader_tests.lilac >>>

Run them with `lilac test --filter=Shaders`.
