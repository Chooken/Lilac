# 3. Painless shaders

The worst bugs in graphics code are the ones with no error message. You add a
`float` to a shader's parameters, forget to change the structure on the CPU
side, and every value after it is off by four bytes. You bind a buffer to
slot 2 when the shader moved it to slot 3. You forget to set one parameter and
it quietly reads as zero. The picture is just wrong, or black, and nothing
says why.

This engine has 24 shaders. While it was being built, every mismatch of that kind
stopped the program with a message, because every value is placed by asking the
shader where it goes, in the style of OpenGL's `glUniform`:

```lilac
fog: ref Program = ref library.compute("Fog.comp")
fog.set[Float32]("density", 0.0009)
fog.set[Vec2]("camera", view.camera)
fog.texture("color", color, ref nearest)
fog.storage[CurveData]("curves", curves)
fog.image("output", target)
fog.dispatch(ref cmd, width, height)
```

There are no slot numbers, offsets or padding anywhere. If you get something
wrong, the program stops and tells you what:

```text
Fog.comp has no constant buffer field called `densty`; it declares: camera half_view domain_origin domain_size probes ...
Fog.comp: `density` is a float in the shader, not a float2
Fog.comp: nothing has set `phase`
Sprite.vert+Gbuffer.frag: `curves.p2` is at byte 16 in the shader and byte 8 in Lilac
Cascade.comp: `output` is declared with a different [format] than this texture has
```

These are checked when the program first runs, not when it compiles. That's
the trade you make for not having a code generator, and in practice it costs
nothing: every shader in a frame is used in the first frame, so all these
errors appear within a second of pressing run. In exchange, the setup is the
same as any other API, adding a parameter means adding one line to the shader
and one `set`, and shaders can be edited while the game is running.

All of this rests on Slang's reflection API, which tells you, for a compiled
shader, every parameter's name, type, offset and binding.

## The rules a shader follows

A shader here is a file in `shaders/`, named for its stage:

```slang
// Illustration: a typical compute shader.
struct Params {
    float2 camera;
    float strength;
};
ConstantBuffer<Params> params;
Sampler2D color;
StructuredBuffer<CurveData> curves;
[format("rgba16f")] RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    // ...
}
```

The file is `Name.comp.slang`, `Name.vert.slang` or `Name.frag.slang`, with
entry points `cs_main`, `vs_main` and `fs_main`. Anything else in that folder
is an include. A few rules come from what SDL_GPU can do, and the compiler
wrapper enforces all of them:

- **Declare parameters in this order:** `ConstantBuffer`s, then `Sampler2D`s,
  then `StructuredBuffer`s, then `RWTexture2D`s, then `RWStructuredBuffer`s.
  The Metal backend numbers each kind in declaration order. Since this is
  checked on every platform, a Windows developer hears about it first. It also
  decides where an `#include` goes, since an include that declares parameters
  has to be placed where those parameters belong in the order.
- **State the format of every `RWTexture2D`**, as `[format("rgba16f")]`.
  Reflection reads it, and `image` compares it with the texture.
- **Use `Sampler2D`, not separate textures and samplers.** SDL_GPU binds them
  as a pair.
- **No matrices in constant buffers.** Their layout rules differ between
  backends. Write them as `float4` rows, or better, avoid them: this engine has
  none, because a 2D engine doesn't need them.
- **Don't pad.** A `float3` followed by a `float` is fine, because each is
  placed at its reflected offset.

## Talking about shapes

First, a vocabulary for both sides to agree on. A `ValueShape` is "float3" or
"int2", and `shape_of[T]` is the Lilac side of that at compile time. Passing
an unsuitable type to `set` is a compile error, so that part *is* caught by
the compiler.

```lilac
// file: src/Shaders/info.lilac
using Standard
using Standard.Collections
using Standard.Io
using SDL.C
using Gpu

Stage: either(Uint32) {
    Vertex
    Fragment
    Compute
}

ScalarKind: either(Uint32) {
    Float
    Int
    Uint
}

/// What one value is to a shader. `set[T]` checks `T` against it.
ValueShape: structure {
    kind: ScalarKind
    components: Uint32

    fits: function (self: ValueShape, other: ValueShape) Bool =>
        self.kind == other.kind and self.components == other.components

    @format: function (self: readonly ValueShape, out: ref Formatter) nothing {
        match self.kind {
            .Float => out.write("float")
            .Int => out.write("int")
            .Uint => out.write("uint")
        }
        if self.components > 1 {
            out.write($"{self.components}")
        }
    }
}

/// The shader's view of the Lilac type `T`.
shape_of[T]: function () shape: ValueShape {
    shape = ValueShape { kind = .Float, components = 1 }
    if @is_same(T, Float32) {
        shape = ValueShape { kind = .Float, components = 1 }
    } else if @is_same(T, Vec2) {
        shape = ValueShape { kind = .Float, components = 2 }
    } else if @is_same(T, Vec3) {
        shape = ValueShape { kind = .Float, components = 3 }
    } else if @is_same(T, Vec4) {
        shape = ValueShape { kind = .Float, components = 4 }
    } else if @is_same(T, Int32) {
        shape = ValueShape { kind = .Int, components = 1 }
    } else if @is_same(T, Int2) {
        shape = ValueShape { kind = .Int, components = 2 }
    } else if @is_same(T, Int3) {
        shape = ValueShape { kind = .Int, components = 3 }
    } else if @is_same(T, Int4) {
        shape = ValueShape { kind = .Int, components = 4 }
    } else if @is_same(T, Uint32) {
        shape = ValueShape { kind = .Uint, components = 1 }
    } else if @is_same(T, Uint2) {
        shape = ValueShape { kind = .Uint, components = 2 }
    } else if @is_same(T, Uint3) {
        shape = ValueShape { kind = .Uint, components = 3 }
    } else if @is_same(T, Uint4) {
        shape = ValueShape { kind = .Uint, components = 4 }
    } else {
        @compile_error("this type has no shader equivalent: use Float32, Int32, Uint32 or a Vec, Int or Uint of 2 to 4; a structure in a storage buffer needs a `describe` method")
    }
}
```

`@is_same` folds at compile time, per instance, and the arms it rules out
are never lowered, so `shape_of[Vec2]` compiles to a single assignment.
`@compile_error` only fires if it's reachable in a live instance, which makes
it the natural "this type isn't allowed" check.

Then what reflection reports. A `FieldInfo` is one value inside a constant
buffer or a buffer element. A `BindingInfo` is anything else you can attach. A
`ShaderInfo` is everything about one compiled entry point, and it holds only
plain data, so a later section can write it to a file.

```lilac
// file: src/Shaders/info.lilac
/// One value in a constant buffer or a storage buffer's element. A nested
/// structure's fields are listed under dotted names, as OpenGL lists them.
FieldInfo: structure {
    name: String
    hash: Uint32
    shape: ValueShape
    offset: Uint32
    /// 0 for one value, else the length of the array.
    count: Uint32
    /// The bytes between array elements.
    stride: Uint32
    was_set: Bool
}

/// A `ConstantBuffer<T>`.
BlockInfo: structure {
    name: String
    slot: Uint32
    size: Uint32
    /// Where its bytes start in the program's copy of the uniforms.
    start: Uint32
    fields: List[FieldInfo]
}

BindingClass: either(Uint32) {
    Sampled
    StorageRead
    StorageWrite
    ImageWrite
}

/// Anything else a shader declares: `Sampler2D`, `StructuredBuffer`,
/// `RWStructuredBuffer` and `RWTexture2D`.
BindingInfo: structure {
    name: String
    hash: Uint32
    class: BindingClass
    slot: Uint32
    texture_kind: TextureKind
    format: SDL_GPUTextureFormat
    /// A buffer's element, as the shader lays it out. `fields` is empty
    /// when the element is one value, then `element` says which.
    stride: Uint32
    element: ValueShape
    fields: List[FieldInfo]
    was_set: Bool
    /// The Lilac type this binding's layout was last checked against.
    checked_type: @bit_native
}

/// One compiled entry point and everything reflection said about it.
ShaderInfo: structure {
    name: String
    stage: Stage
    format: SDL_GPUShaderFormat
    entry: String
    code: List[Uint8]
    blocks: List[BlockInfo]
    bindings: List[BindingInfo]
    uniform_bytes: Uint32
    thread_x: Uint32
    thread_y: Uint32
    thread_z: Uint32

    count_of: function (self: readonly ShaderInfo, class: BindingClass) count: Uint32 {
        count = 0
        i: Int = 0
        loop if i < self.bindings.get_count() {
            if self.bindings.read(i).class == class {
                count += 1
            }
            i += 1
        }
    }
}
```

The compiler wrapper collects every problem before stopping, because getting
one error per run is a slow way to fix four mistakes.

```lilac
// file: src/Shaders/info.lilac
/// What went wrong while compiling, all of it, then the caller decides.
Problems: structure {
    items: List[String]

    new: function () Problems => Problems { items = List[String].new() }

    add: function (self, text: Format) nothing {
        self.items.add(String.new(text))
    }

    any: function (self: readonly Problems) Bool => self.items.get_count() > 0

    show: function (self: readonly Problems) nothing {
        i: Int = 0
        loop if i < self.items.get_count() {
            print_error($"shader error: {self.items.read(i)}\n")
            i += 1
        }
    }
}
```

## Asking Slang

The compile and reflection code lives in its own namespace, `Shaders.Compile`,
because it's the only code that names Slang. The rest of the engine only
sees `ShaderInfo`.

```lilac
// file: src/Shaders/Compile/compile.lilac
using Standard
using Standard.C
using Standard.Collections
using Standard.Io
using Slang.C
using SDL.C
using Gpu

CompileTarget: either {
    Spirv
    Metal
}

DeclaredClass: either {
    Uniform
    Sampled
    StorageRead
    ImageWrite
    StorageWrite
}

/// One shader parameter, in declaration order, and where SPIR-V must put it.
Declared: structure {
    name: String
    class: DeclaredClass
    slang_set: Uint32
    slang_binding: Uint32
    sdl_set: Uint32
    sdl_binding: Uint32
}
```

Slang's newer interface is a set of C++ classes, which a C binding can't reach.
Its older C interface, the `sp*` functions, has the compile request and the
whole reflection API, which is all we need.

Reflection hands you a tree of types. The walk flattens it into a list of
values with byte offsets. A nested structure becomes dotted names, the way
OpenGL lists them, so a field `sun` of a structure with a `color` is set as
`"sun.color"`.

```lilac
// file: src/Shaders/Compile/compile.lilac
// Reflection -----------------------------------------------------------------

value_shape: function (type: ref SlangReflectionType, name: readonly String, problems: ref Problems) shape: ValueShape {
    scalar: SlangScalarType = spReflectionType_GetScalarType(ref type)
    components: Uint32 = 1
    if spReflectionType_GetKind(ref type) == SLANG_TYPE_KIND_VECTOR {
        components = spReflectionType_GetElementCount(ref type).to_uint32_wrapping()
        scalar = spReflectionType_GetScalarType(ref spReflectionType_GetElementType(ref type))
    }
    shape = ValueShape { kind = .Float, components = components }
    if scalar == SLANG_SCALAR_TYPE_INT32 {
        shape.kind = .Int
    } else if scalar == SLANG_SCALAR_TYPE_UINT32 {
        shape.kind = .Uint
    } else if scalar != SLANG_SCALAR_TYPE_FLOAT32 {
        problems.add($"`{name}`: only 32-bit float, int and uint values can be set from Lilac")
    }
}

is_value: function (kind: SlangTypeKind) Bool => kind == SLANG_TYPE_KIND_SCALAR or kind == SLANG_TYPE_KIND_VECTOR

/// Adds the value at `layout`, or each of its fields, under `name`.
add_value: function (layout: ref SlangReflectionTypeLayout, name: readonly String, offset: Uint32, fields: ref List[FieldInfo], problems: ref Problems) nothing {
    type: ref SlangReflectionType = ref spReflectionTypeLayout_GetType(ref layout)
    kind: SlangTypeKind = spReflectionType_GetKind(ref type)
    if kind == SLANG_TYPE_KIND_STRUCT {
        add_fields(ref layout, $"{name}.", offset, ref fields, ref problems)
    } else if is_value(kind) {
        fields.add(FieldInfo { name = name, hash = hash_string(name), shape = value_shape(ref type, name, ref problems), offset = offset, count = 0, stride = 0, was_set = false })
    } else if kind == SLANG_TYPE_KIND_ARRAY {
        element: ref SlangReflectionTypeLayout = ref spReflectionTypeLayout_GetElementTypeLayout(ref layout)
        element_type: ref SlangReflectionType = ref spReflectionTypeLayout_GetType(ref element)
        if is_value(spReflectionType_GetKind(ref element_type)) {
            fields.add(FieldInfo {
                name = name
                hash = hash_string(name)
                shape = value_shape(ref element_type, name, ref problems)
                offset = offset
                count = spReflectionType_GetElementCount(ref type).to_uint32_wrapping()
                stride = spReflectionTypeLayout_GetElementStride(ref layout, SLANG_PARAMETER_CATEGORY_UNIFORM).to_uint32_wrapping()
                was_set = false
            })
        } else {
            problems.add($"`{name}`: an array of structures belongs in a StructuredBuffer")
        }
    } else {
        problems.add($"`{name}`: Lilac cannot set this type; write matrices as float4 rows")
    }
}

add_fields: function (layout: ref SlangReflectionTypeLayout, prefix: readonly String, base: Uint32, fields: ref List[FieldInfo], problems: ref Problems) nothing {
    count: Uint32 = spReflectionTypeLayout_GetFieldCount(ref layout)
    index: Uint32 = 0
    loop if index < count {
        field: ref SlangReflectionVariableLayout = ref spReflectionTypeLayout_GetFieldByIndex(ref layout, index)
        name: String = $"{prefix}{spReflectionVariable_GetName(ref spReflectionVariableLayout_GetVariable(ref field))}"
        offset: Uint32 = spReflectionVariableLayout_GetOffset(ref field, SLANG_PARAMETER_CATEGORY_UNIFORM).to_uint32_wrapping()
        add_value(ref spReflectionVariableLayout_GetTypeLayout(ref field), name, base + offset, ref fields, ref problems)
        index += 1
    }
}
```

Textures need their shape, and written textures need their format translated
to SDL's enumeration.

```lilac
// file: src/Shaders/Compile/compile.lilac
texture_kind_of: function (shape: SlangResourceShape, name: readonly String, problems: ref Problems) kind: TextureKind {
    kind = .Flat
    bits: Bits32 = shape.to_bits()
    base: Bits32 = bits.intersection(SLANG_RESOURCE_BASE_SHAPE_MASK.to_bits())
    if base == SLANG_TEXTURE_3D.to_bits() {
        kind = .Volume
    } else if base != SLANG_TEXTURE_2D.to_bits() {
        problems.add($"`{name}`: only 2D, 2D array and 3D textures are supported")
    } else if bits.intersects(SLANG_TEXTURE_ARRAY_FLAG.to_bits()) {
        kind = .Layers
    }
}

/// The SDL format of a shader's `[format("...")]`.
sdl_format_of: function (format: SlangImageFormat, name: readonly String, problems: ref Problems) sdl: SDL_GPUTextureFormat {
    sdl = SDL_GPU_TEXTUREFORMAT_INVALID
    if format == SLANG_IMAGE_FORMAT_rgba16f {
        sdl = SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT
    } else if format == SLANG_IMAGE_FORMAT_rgba32f {
        sdl = SDL_GPU_TEXTUREFORMAT_R32G32B32A32_FLOAT
    } else if format == SLANG_IMAGE_FORMAT_rg32f {
        sdl = SDL_GPU_TEXTUREFORMAT_R32G32_FLOAT
    } else if format == SLANG_IMAGE_FORMAT_r32f {
        sdl = SDL_GPU_TEXTUREFORMAT_R32_FLOAT
    } else if format == SLANG_IMAGE_FORMAT_rgba8 {
        sdl = SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM
    } else {
        problems.add($"`{name}`: state its format, as [format(\"rgba16f\")]: SDL_GPU's storage formats are rgba8, rgba16f, r32f, rg32f and rgba32f")
    }
}
```

Then each top-level parameter is sorted into one of the five classes SDL_GPU
distinguishes.

```lilac
// file: src/Shaders/Compile/compile.lilac
classify: function (layout: ref SlangReflectionTypeLayout, name: readonly String, problems: ref Problems) class: DeclaredClass {
    class = .Uniform
    type: ref SlangReflectionType = ref spReflectionTypeLayout_GetType(ref layout)
    kind: SlangTypeKind = spReflectionTypeLayout_getKind(ref layout)
    if kind == SLANG_TYPE_KIND_CONSTANT_BUFFER {
        return
    }
    if kind != SLANG_TYPE_KIND_RESOURCE {
        problems.add($"`{name}`: only ConstantBuffer, Sampler2D, StructuredBuffer, RWStructuredBuffer and RWTexture2D can be bound")
        return
    }
    shape: SlangResourceShape = spReflectionType_GetResourceShape(ref type)
    writes: Bool = spReflectionType_GetResourceAccess(ref type) == SLANG_RESOURCE_ACCESS_READ_WRITE
    if shape == SLANG_STRUCTURED_BUFFER {
        class = if writes then .StorageWrite else .StorageRead
    } else if writes {
        class = .ImageWrite
    } else if shape.to_bits().intersects(SLANG_TEXTURE_COMBINED_FLAG.to_bits()) {
        class = .Sampled
    } else {
        problems.add($"`{name}`: SDL_GPU binds a texture and sampler together, so declare it as a Sampler2D")
    }
}

rank_of: function (class: DeclaredClass) rank: Int {
    rank = 0
    match class {
        .Uniform => rank = 0
        .Sampled => rank = 1
        .StorageRead => rank = 2
        .ImageWrite => rank = 3
        .StorageWrite => rank = 4
    }
}
```

## Where SDL_GPU wants things

Here's the awkward part. SDL_GPU doesn't let you choose descriptor sets. Each
kind of resource has a fixed home:

| Stage | Set 0 | Set 1 | Set 2 | Set 3 |
| --- | --- | --- | --- | --- |
| Compute | sampled, then read-only storage | read-write textures, then read-write buffers | uniforms | |
| Vertex | sampled, then read-only storage | uniforms | | |
| Fragment | | | sampled, then read-only storage | uniforms |

Slang, meanwhile, numbers parameters in declaration order: binding 0, 1, 2,
all in space 0. The usual fix is to write `[[vk::binding(3, 2)]]` on every
parameter of every shader, and it's precisely the kind of hand-kept number
this chapter is trying to get rid of.

The alternative is cheap once you have reflection. You know what each
parameter is, so you know where it has to go. SPIR-V is a flat list of words,
and the set and binding of each resource are single words in `OpDecorate`
instructions. So compile, then patch those words.

First the plan: where each parameter is to go.

```lilac
// file: src/Shaders/Compile/compile.lilac
/// Metal numbers each kind of binding in declaration order, and SDL_GPU wants
/// constant buffers, then read-only buffers, then written ones. Checked on
/// every platform, so a Windows developer hears about it first.
check_declaration_order: function (declared: readonly List[Declared], problems: ref Problems) nothing {
    i: Int = 1
    loop if i < declared.get_count() {
        if rank_of(declared.read(i).class) < rank_of(declared.read(i - 1).class) {
            problems.add($"`{declared.read(i).name}` comes after `{declared.read(i - 1).name}`: declare ConstantBuffers, then Sampler2Ds, then StructuredBuffers, then RWTexture2Ds, then RWStructuredBuffers")
        }
        i += 1
    }
}

place: function (declared: ref List[Declared], class: DeclaredClass, set: Uint32, first: Uint32) next: Uint32 {
    next = first
    i: Int = 0
    loop if i < declared.get_count() {
        one: ref Declared = ref declared.get(i)
        if one.class == class {
            one.sdl_set = set
            one.sdl_binding = next
            next += 1
        }
        i += 1
    }
}

/// SDL_GPU's fixed descriptor layout for SPIR-V.
assign_slots: function (stage: Stage, declared: ref List[Declared]) nothing {
    match stage {
        .Compute => {
            after_sampled: Uint32 = place(ref declared, .Sampled, 0, 0)
            place(ref declared, .StorageRead, 0, after_sampled)
            after_images: Uint32 = place(ref declared, .ImageWrite, 1, 0)
            place(ref declared, .StorageWrite, 1, after_images)
            place(ref declared, .Uniform, 2, 0)
        }
        .Vertex => {
            after_sampled: Uint32 = place(ref declared, .Sampled, 0, 0)
            place(ref declared, .StorageRead, 0, after_sampled)
            place(ref declared, .Uniform, 1, 0)
        }
        .Fragment => {
            after_sampled: Uint32 = place(ref declared, .Sampled, 2, 0)
            place(ref declared, .StorageRead, 2, after_sampled)
            place(ref declared, .Uniform, 3, 0)
        }
    }
}
```

`reflect_parameters` then fills the `ShaderInfo` and returns the `Declared`
list, which pairs each parameter's Slang position with its SDL position. Note
the `slot` counter per class, which gives each binding its index within its
kind, the number SDL's `SDL_BindGPU*` calls care about.

```lilac
// file: src/Shaders/Compile/compile.lilac
/// Reads every parameter: fills `info`'s blocks and bindings, returns the
/// declaration list for slot assignment.
reflect_parameters: function (reflection: ref SlangReflection, info: ref ShaderInfo, problems: ref Problems) declared: List[Declared] {
    declared = List[Declared].new()
    count: Uint32 = spReflection_GetParameterCount(ref reflection)
    slots: @array(Uint32, 5) = @array(Uint32, 5) {}
    index: Uint32 = 0
    loop if index < count {
        parameter: ref SlangReflectionParameter = ref spReflection_GetParameterByIndex(ref reflection, index)
        index += 1
        name: String = $"{spReflectionVariable_GetName(ref spReflectionVariableLayout_GetVariable(ref parameter))}"
        layout: ref SlangReflectionTypeLayout = ref spReflectionVariableLayout_GetTypeLayout(ref parameter)
        class: DeclaredClass = classify(ref layout, name, ref problems)
        declared.add(Declared {
            name = name
            class = class
            slang_set = spReflectionParameter_GetBindingSpace(ref parameter)
            slang_binding = spReflectionParameter_GetBindingIndex(ref parameter)
            sdl_set = 0
            sdl_binding = 0
        })
        rank: @bit_native = rank_of(class) as @bit_native
        slot: Uint32 = @array_at(ref slots, rank)
        @array_at(ref slots, rank) = slot + 1

        if class == .Uniform {
            element: ref SlangReflectionTypeLayout = ref spReflectionTypeLayout_GetElementTypeLayout(ref layout)
            fields: List[FieldInfo] = List[FieldInfo].new()
            add_fields(ref element, "", 0, ref fields, ref problems)
            size: Uint32 = spReflectionTypeLayout_GetSize(ref element, SLANG_PARAMETER_CATEGORY_UNIFORM).to_uint32_wrapping()
            info.blocks.add(BlockInfo { name = name, slot = slot, size = size, start = info.uniform_bytes, fields = fields })
            info.uniform_bytes += size
            continue
        }

        binding: BindingInfo {
            name = name
            hash = hash_string(name)
            class = .Sampled
            slot = slot
            texture_kind = .Flat
            format = SDL_GPU_TEXTUREFORMAT_INVALID
            stride = 0
            element = ValueShape { kind = .Float, components = 1 }
            fields = List[FieldInfo].new()
            was_set = false
            checked_type = 0x0
        }
        match class {
            .StorageRead => binding.class = .StorageRead
            .StorageWrite => binding.class = .StorageWrite
            .ImageWrite => binding.class = .ImageWrite
            .Sampled => binding.class = .Sampled
            .Uniform => @trap()
        }
        if class == .StorageRead or class == .StorageWrite {
            element: ref SlangReflectionTypeLayout = ref spReflectionTypeLayout_GetElementTypeLayout(ref layout)
            element_type: ref SlangReflectionType = ref spReflectionTypeLayout_GetType(ref element)
            binding.stride = spReflectionTypeLayout_GetStride(ref element, SLANG_PARAMETER_CATEGORY_UNIFORM).to_uint32_wrapping()
            if is_value(spReflectionType_GetKind(ref element_type)) {
                binding.element = value_shape(ref element_type, name, ref problems)
            } else {
                add_fields(ref element, "", 0, ref binding.fields, ref problems)
            }
        } else if class == .Sampled or class == .ImageWrite {
            binding.texture_kind = texture_kind_of(spReflectionType_GetResourceShape(ref spReflectionTypeLayout_GetType(ref layout)), name, ref problems)
            if class == .ImageWrite {
                binding.format = sdl_format_of(spReflectionVariableLayout_GetImageFormat(ref parameter), name, ref problems)
            }
        }
        info.bindings.add(binding)
    }
}
```

The name hash has to be unique within a shader, or `set` could write to the
wrong place, so that's where it's checked.

```lilac
// file: src/Shaders/Compile/compile.lilac
/// Two names of one shader must not share a hash; `set` could not tell them
/// apart. Never seen in practice, and this makes sure of it.
check_hashes: function (info: readonly ShaderInfo, problems: ref Problems) nothing {
    seen: List[Uint32] = List[Uint32].new()
    b: Int = 0
    loop if b < info.blocks.get_count() {
        f: Int = 0
        fields: readonly List[FieldInfo] = ref info.blocks.read(b).fields
        loop if f < fields.get_count() {
            note_hash(ref seen, fields.read(f).hash, fields.read(f).name, ref problems)
            f += 1
        }
        b += 1
    }
    b = 0
    loop if b < info.bindings.get_count() {
        note_hash(ref seen, info.bindings.read(b).hash, info.bindings.read(b).name, ref problems)
        b += 1
    }
}

note_hash: function (seen: ref List[Uint32], hash: Uint32, name: readonly String, problems: ref Problems) nothing {
    i: Int = 0
    loop if i < seen.get_count() {
        if seen.read(i) == hash {
            problems.add($"`{name}` shares its hash or its name with another parameter: rename it")
        }
        i += 1
    }
    seen.add(hash)
}
```

The patch itself. A SPIR-V module starts with a five-word header. After that
each instruction's first word is its length in the high 16 bits and its opcode
in the low 16. `OpDecorate` is opcode 71, `id decoration value...`, and the two
decorations we want are 33 (`Binding`) and 34 (`DescriptorSet`). Collect the
position of each pair of words per id, then rewrite them.

```lilac
// file: src/Shaders/Compile/compile.lilac
// SPIR-V ---------------------------------------------------------------------

Decorated: structure {
    id: Uint32
    set_word: Int
    binding_word: Int
}

find_or_add: function (found: ref List[Decorated], id: Uint32) index: Int {
    index = 0
    loop if index < found.get_count() {
        if found.read(index).id == id {
            return
        }
        index += 1
    }
    found.add(Decorated { id = id, set_word = -1, binding_word = -1 })
}

OP_DECORATE: Uint32 => 71 as Uint32
DECORATION_BINDING: Uint32 => 33 as Uint32
DECORATION_DESCRIPTOR_SET: Uint32 => 34 as Uint32

/// Rewrites every (set, binding) Slang chose to the one SDL_GPU expects.
patch_spirv: function (words: ref List[Uint32], declared: readonly List[Declared]) nothing {
    found: List[Decorated] = List[Decorated].new()
    i: Int = 5
    loop if i < words.get_count() {
        first: Bits32 = words.read(i).to_bits()
        opcode: Uint32 = first.intersection(0xFFFF as Bits32).to_uint32()
        length: Int = first.shift_right(16).to_uint32().to_int_wrapping()
        if opcode == OP_DECORATE {
            decoration: Uint32 = words.read(i + 2)
            if decoration == DECORATION_BINDING {
                found.get(find_or_add(ref found, words.read(i + 1))).binding_word = i + 3
            } else if decoration == DECORATION_DESCRIPTOR_SET {
                found.get(find_or_add(ref found, words.read(i + 1))).set_word = i + 3
            }
        }
        i += length
    }
    d: Int = 0
    loop if d < found.get_count() {
        one: Decorated = found.read(d)
        if one.set_word >= 0 and one.binding_word >= 0 {
            old_set: Uint32 = words.read(one.set_word)
            old_binding: Uint32 = words.read(one.binding_word)
            r: Int = 0
            loop if r < declared.get_count() {
                entry: readonly Declared = ref declared.read(r)
                if entry.slang_set == old_set and entry.slang_binding == old_binding {
                    words.get(one.set_word) = entry.sdl_set
                    words.get(one.binding_word) = entry.sdl_binding
                    break
                }
                r += 1
            }
        }
        d += 1
    }
}
```

Metal doesn't need any of this. SDL_GPU binds MSL resources by their index
within their kind, and Slang's MSL output numbers them in declaration order,
which is why that order is a rule.

## Compiling one shader

`compile` is one Slang request per shader, and takes about 49 ms. There's one
wrinkle worth remembering. Slang renames every SPIR-V entry point to `main`
regardless of what the source calls it, while Metal doesn't allow a function
called `main` and keeps the source name. The `entry` field records what SDL
must be told for each. If you see `SDL_CreateGPUComputePipeline` fail with
"entry point not found", this is the place to look.

```lilac
// file: src/Shaders/Compile/compile.lilac
// Compiling ------------------------------------------------------------------

stage_of: function (name: readonly String) stage: Stage {
    stage = .Compute
    if name.ends_with(".vert") {
        stage = .Vertex
    } else if name.ends_with(".frag") {
        stage = .Fragment
    }
}

entry_text: function (stage: Stage) text: String {
    text = String.new("cs_main")
    match stage {
        .Vertex => text = String.new("vs_main")
        .Fragment => text = String.new("fs_main")
        .Compute => {}
    }
}
```

```lilac
// file: src/Shaders/Compile/compile.lilac
/// Compiles `shaders/<name>.slang` for one backend. `problems` says what
/// went wrong; the result means nothing when it has any.
compile: function (session: ref SlangSession, name: readonly String, target: CompileTarget, problems: ref Problems) info: ShaderInfo {
    stage: Stage = stage_of(name)
    is_metal: Bool = target == .Metal
    info = ShaderInfo {
        name = name
        stage = stage
        format = if is_metal then SDL_GPU_SHADERFORMAT_MSL else SDL_GPU_SHADERFORMAT_SPIRV
        // Slang names every SPIR-V entry point `main`, whatever the source says.
        entry = if is_metal then entry_text(stage) else String.new("main")
        code = List[Uint8].new()
        blocks = List[BlockInfo].new()
        bindings = List[BindingInfo].new()
        uniform_bytes = 0
        thread_x = 0
        thread_y = 0
        thread_z = 0
    }

    slang_stage: SlangStage = SLANG_STAGE_COMPUTE
    match stage {
        .Vertex => slang_stage = SLANG_STAGE_VERTEX
        .Fragment => slang_stage = SLANG_STAGE_FRAGMENT
        .Compute => {}
    }

    path: List[CChar] = c_text($"shaders/{name}.slang")
    request: ref SlangCompileRequest = ref spCreateCompileRequest(ref session)
    index: CInt = spAddCodeGenTarget(ref request, if is_metal then SLANG_METAL else SLANG_SPIRV)
    profile: CString = CString.literal(if is_metal then "metal\x00" else "spirv_1_3\x00")
    spSetTargetProfile(ref request, index, spFindProfile(ref session, profile))
    spSetTargetLineDirectiveMode(ref request, index, SLANG_LINE_DIRECTIVE_MODE_NONE)
    unit: CInt = spAddTranslationUnit(ref request, SLANG_SOURCE_LANGUAGE_SLANG, CString.literal("shader\x00"))
    spAddTranslationUnitSourceFile(ref request, unit, as_cstring(ref path))
    entry_name: List[CChar] = c_text(entry_text(stage))
    spAddEntryPoint(ref request, unit, as_cstring(ref entry_name), slang_stage)
    outcome: SlangResult = spCompile(ref request)
    diagnostics: CString = spGetDiagnosticOutput(ref request)
    if not diagnostics.is_null() and diagnostics.count() > 0 {
        print_error($"{diagnostics}")
    }
    if outcome < 0 {
        problems.add($"{name} did not compile")
        spDestroyCompileRequest(ref request)
        return
    }

    reflection: ref SlangReflection = ref spGetReflection(ref request)
    declared: List[Declared] = reflect_parameters(ref reflection, ref info, ref problems)
    check_declaration_order(declared, ref problems)
    check_hashes(info, ref problems)
    assign_slots(stage, ref declared)

    size: Uint = 0
    code: ref unknown = spGetEntryPointCode(ref request, 0, ref size)
    if is_metal {
        n: Uint = 0
        loop if n < size {
            info.code.add(@ptr_add(code, n as @bit_native) as ref Uint8)
            n += 1
        }
    } else {
        words: List[Uint32] = List[Uint32].new()
        count: Int = (size / 4).to_int_wrapping()
        n: Int = 0
        loop if n < count {
            words.add(@ptr_add(code, (n * 4) as @bit_native) as ref Uint32)
            n += 1
        }
        patch_spirv(ref words, declared)
        n = 0
        loop if n < count {
            bits: Bits32 = words.read(n).to_bits()
            info.code.add(bits.intersection(0xFF as Bits32).to_uint32().to_uint8_wrapping())
            info.code.add(bits.shift_right(8).intersection(0xFF as Bits32).to_uint32().to_uint8_wrapping())
            info.code.add(bits.shift_right(16).intersection(0xFF as Bits32).to_uint32().to_uint8_wrapping())
            info.code.add(bits.shift_right(24).to_uint32().to_uint8_wrapping())
            n += 1
        }
    }

    sizes: @array(SlangUInt, 3) = @array(SlangUInt, 3) { }
    point: ref SlangReflectionEntryPoint = ref spReflection_getEntryPointByIndex(ref reflection, 0)
    spReflectionEntryPoint_getComputeThreadGroupSize(ref point, 3, ref @array_at(ref sizes, 0x0))
    info.thread_x = @array_at(ref sizes, 0x0).to_uint32_wrapping()
    info.thread_y = @array_at(ref sizes, 0x1).to_uint32_wrapping()
    info.thread_z = @array_at(ref sizes, 0x2).to_uint32_wrapping()
    spDestroyCompileRequest(ref request)
}
```

## The Program object

A `Program` holds one `StageState` per stage. Each state is the shader's
reflection, a byte array that mirrors its constant buffers, and arrays of what's
bound to it. Nothing is sent to the GPU until a dispatch or a draw.

```lilac
// file: src/Shaders/program.lilac
using Standard
using Standard.C
using Standard.Collections
using Standard.Io
using SDL.C
using Gpu

Blend: either {
    Opaque
    Premultiplied
    Additive
}

/// The fixed state of a graphics program.
GraphicsDesc: structure {
    colors: List[SDL_GPUTextureFormat]
    blend: Blend
    /// `SDL_GPU_TEXTUREFORMAT_INVALID` for no depth buffer.
    depth: SDL_GPUTextureFormat
    depth_test: Bool
    depth_write: Bool
}

first_or_null[T]: function (list: ref List[T]) item: ref T {
    item = ref null[T]()
    if list.get_count() > 0 {
        item = ref list.get(0)
    }
}
```

```lilac
// file: src/Shaders/program.lilac
/// One stage's reflection, its uniform bytes and what is bound to it.
StageState: structure {
    info: ShaderInfo
    uniforms: List[Uint8]
    samplers: List[SDL_GPUTextureSamplerBinding]
    reads: List[CPointer[SDL_GPUBuffer]]
    images: List[SDL_GPUStorageTextureReadWriteBinding]
    writes: List[SDL_GPUStorageBufferReadWriteBinding]
    /// When the source was last compiled from, for hot reload.
    stamp: SDL_Time

    new: function (info: ShaderInfo) stage: StageState {
        stage = StageState {
            stamp = 0
            uniforms = List[Uint8].new()
            samplers = List[SDL_GPUTextureSamplerBinding].new()
            reads = List[CPointer[SDL_GPUBuffer]].new()
            images = List[SDL_GPUStorageTextureReadWriteBinding].new()
            writes = List[SDL_GPUStorageBufferReadWriteBinding].new()
            info = info
        }
        i: Uint32 = 0
        loop if i < stage.info.uniform_bytes {
            stage.uniforms.add(0 as Uint8)
            i += 1
        }
        grow[SDL_GPUTextureSamplerBinding](ref stage.samplers, stage.info.count_of(.Sampled))
        grow[CPointer[SDL_GPUBuffer]](ref stage.reads, stage.info.count_of(.StorageRead))
        grow[SDL_GPUStorageTextureReadWriteBinding](ref stage.images, stage.info.count_of(.ImageWrite))
        grow[SDL_GPUStorageBufferReadWriteBinding](ref stage.writes, stage.info.count_of(.StorageWrite))
    }

    private {
        grow[T]: function (list: ref List[T], count: Uint32) nothing {
            i: Uint32 = 0
            loop if i < count {
                list.add(zeroed[T]())
                i += 1
            }
        }
    }

    uniform_address: function (self, offset: Uint32) ref unknown =>
        @ptr_add(ref self.uniforms.get(0) as ref unknown, (offset as Uint) as @bit_native)

    /// Takes every value and binding `old` has, by name: a reload keeps them
    /// even when the new layout put them somewhere else.
    take_values_of: function (self, old: ref StageState) nothing {
        b: Int = 0
        loop if b < self.info.blocks.get_count() {
            block: ref BlockInfo = ref self.info.blocks.get(b)
            old_block: ref BlockInfo = ref old.info.blocks.get(b)
            f: Int = 0
            loop if f < block.fields.get_count() {
                field: ref FieldInfo = ref block.fields.get(f)
                o: Int = 0
                loop if o < old_block.fields.get_count() {
                    from: ref FieldInfo = ref old_block.fields.get(o)
                    if from.hash == field.hash {
                        elements: Uint32 = field.count.max(1)
                        element: Uint32 = 0
                        loop if element < elements {
                            @memcpy(
                                self.uniform_address(block.start + field.offset + element * field.stride),
                                old.uniform_address(old_block.start + from.offset + element * from.stride),
                                ((field.shape.components * 4) as Uint) as @bit_native
                            )
                            element += 1
                        }
                        field.was_set = from.was_set
                    }
                    o += 1
                }
                f += 1
            }
            b += 1
        }
        b = 0
        loop if b < self.info.bindings.get_count() {
            binding: ref BindingInfo = ref self.info.bindings.get(b)
            o: Int = 0
            loop if o < old.info.bindings.get_count() {
                from: ref BindingInfo = ref old.info.bindings.get(o)
                if from.hash == binding.hash {
                    to_slot: Int = (binding.slot as Uint).to_int_wrapping()
                    from_slot: Int = (from.slot as Uint).to_int_wrapping()
                    match binding.class {
                        .Sampled => self.samplers.get(to_slot) = old.samplers.read(from_slot)
                        .StorageRead => self.reads.get(to_slot) = old.reads.read(from_slot)
                        .ImageWrite => self.images.get(to_slot) = old.images.read(from_slot)
                        .StorageWrite => self.writes.get(to_slot) = old.writes.read(from_slot)
                    }
                    binding.was_set = from.was_set
                    binding.checked_type = from.checked_type
                }
                o += 1
            }
            b += 1
        }
    }
}
```

`take_values_of` is for hot reload, which the next chapter covers. It copies
everything over by name, so a reloaded shader that moved a field keeps working.

A name can exist in more than one stage. The vertex and fragment shader of a
graphics program often both declare `camera`, and `set` must write both. So a
search is a `Cursor` that walks the stages, and each setter loops until the
search runs out.

```lilac
// file: src/Shaders/program.lilac
/// Where a search over every stage has got to.
Cursor: structure {
    stage: Int
    block: Int
    index: Int

    new: function () Cursor => Cursor { stage = 0, block = 0, index = 0 }
}
```

Now the API. Values are kept between frames, which is the behaviour of
`glUniform`, and most passes only set what changes.

```lilac
// file: src/Shaders/program.lilac
/// A linked shader program: compute, or vertex plus fragment. Parameters are
/// set by name, like `glUniform`; reflection says where each one goes.
Program: structure {
    name: String
    device: ref SDL_GPUDevice
    stages: List[StageState]
    compute: ref SDL_GPUComputePipeline
    graphics: ref SDL_GPUGraphicsPipeline
    desc: GraphicsDesc
    /// Every declared parameter has been given a value.
    ready: Bool

    /// Sets a value in any `ConstantBuffer`, the way `glUniform` does. The
    /// value is kept: set what changes, the rest stays.
    set[T]: function (self, name: @byte_buffer, value: T) nothing {
        self.write_uniform[T](name, value, false, 0)
    }

    /// Sets one element of an array in a `ConstantBuffer`.
    set_at[T]: function (self, name: @byte_buffer, index: Uint32, value: T) nothing {
        self.write_uniform[T](name, value, true, index)
    }
```

Textures and images check their kind and format.

```lilac
// file: src/Shaders/program.lilac
    /// Binds a texture to a `Sampler2D` (or array, or 3D) by name.
    texture: function (self, name: @byte_buffer, texture: Texture, sampler: ref SDL_GPUSampler) nothing {
        found: Bool = false
        hash: Uint32 = hash_name(name)
        at: Cursor = Cursor.new()
        loop if self.next_binding(hash, ref at) {
            stage: ref StageState = ref self.stages.get(at.stage)
            binding: ref BindingInfo = ref stage.info.bindings.get(at.index - 1)
            if binding.class != .Sampled {
                self.wrong_class(name, "texture")
            }
            if binding.texture_kind != texture.kind {
                @panic($"{self.name}: `{name}` wants a different kind of texture (2D, array or 3D)")
            }
            stage.samplers.get((binding.slot as Uint).to_int_wrapping()) = SDL_GPUTextureSamplerBinding { texture = ref texture.handle, sampler = ref sampler }
            binding.was_set = true
            found = true
        }
        if not found {
            self.no_such(name, "texture")
        }
    }

    /// Binds a texture a compute shader writes (an `RWTexture2D`) by name.
    image: function (self, name: @byte_buffer, texture: Texture) nothing {
        self.image_layer(name, texture, 0)
    }

    /// Binds one layer of an array texture a compute shader writes.
    image_layer: function (self, name: @byte_buffer, texture: Texture, layer: Uint32) nothing {
        found: Bool = false
        hash: Uint32 = hash_name(name)
        at: Cursor = Cursor.new()
        loop if self.next_binding(hash, ref at) {
            stage: ref StageState = ref self.stages.get(at.stage)
            binding: ref BindingInfo = ref stage.info.bindings.get(at.index - 1)
            if binding.class != .ImageWrite {
                self.wrong_class(name, "image")
            }
            if binding.format != texture.format {
                @panic($"{self.name}: `{name}` is declared with a different [format] than this texture has")
            }
            written: SDL_GPUStorageTextureReadWriteBinding = zeroed[SDL_GPUStorageTextureReadWriteBinding]()
            written.texture = ref texture.handle
            written.layer = layer
            stage.images.get((binding.slot as Uint).to_int_wrapping()) = written
            binding.was_set = true
            found = true
        }
        if not found {
            self.no_such(name, "image")
        }
    }
```

## Storage buffers: one line per field

A constant buffer is laid out by the `Program`, byte by byte. A storage buffer
is different. It holds thousands of elements, written by Lilac as a `List` of a
structure, so the structure has to match what the shader declares. How do we
check that without a code generator?

The structure says what its fields are called, once, and a small method does
the rest. Here is the real thing from the next chapter:

```lilac
CurveData: structure {
    p0: Vec2
    p1: Vec2
    p2: Vec2

    describe: function (self, check: ref LayoutCheck) nothing {
        check.field[Vec2]("p0", ref self.p0)
        check.field[Vec2]("p1", ref self.p1)
        check.field[Vec2]("p2", ref self.p2)
    }
}
```

`check.field` finds each field's real offset by subtracting addresses, and
compares it with what the shader says. It compares the type too. At the end,
if the shader has a field `describe` didn't mention, that's an error too.

`storage[T]` runs this once per binding, per `T`. To know whether it has
already checked this `T`, it needs a value that identifies the type, and it
uses the address of the `layout_matches[T]` instance. Each generic instance
is a distinct function, so its address is as good as a type id.

```lilac
// file: src/Shaders/program.lilac
    /// Binds a `StructuredBuffer<T>` or `RWStructuredBuffer<T>` by name. The
    /// first time, `T` is compared with what the shader says the element is.
    storage[T]: function (self, name: @byte_buffer, buffer: StorageBuffer[T]) nothing {
        found: Bool = false
        hash: Uint32 = hash_name(name)
        at: Cursor = Cursor.new()
        loop if self.next_binding(hash, ref at) {
            stage: ref StageState = ref self.stages.get(at.stage)
            binding: ref BindingInfo = ref stage.info.bindings.get(at.index - 1)
            type: @bit_native = @ptr_to_address(ref layout_matches[T] as ref unknown)
            if binding.checked_type != type {
                layout_matches[T](self.name, ref binding)
                binding.checked_type = type
            }
            self.bind_buffer(name, ref stage, ref binding, ref buffer.handle)
            found = true
        }
        if not found {
            self.no_such(name, "storage buffer")
        }
    }

    /// Binds a buffer built from this shader's own `layout`.
    storage_laid_out: function (self, name: @byte_buffer, buffer: LaidOutBuffer) nothing {
        found: Bool = false
        hash: Uint32 = hash_name(name)
        at: Cursor = Cursor.new()
        loop if self.next_binding(hash, ref at) {
            stage: ref StageState = ref self.stages.get(at.stage)
            binding: ref BindingInfo = ref stage.info.bindings.get(at.index - 1)
            if binding.stride != buffer.stride {
                @panic($"{self.name}: `{name}` has {binding.stride}-byte elements; this buffer has {buffer.stride}")
            }
            self.bind_buffer(name, ref stage, ref binding, ref buffer.handle)
            found = true
        }
        if not found {
            self.no_such(name, "storage buffer")
        }
    }

    /// One element of a storage buffer as the shader lays it out, for
    /// writing fields where the shader says they go.
    layout: function (self, name: @byte_buffer) result: BufferLayout {
        at: Cursor = Cursor.new()
        if not self.next_binding(hash_name(name), ref at) {
            self.no_such(name, "storage buffer")
        }
        binding: readonly BindingInfo = ref self.stages.read(at.stage).info.bindings.read(at.index - 1)
        result = BufferLayout { program = self.name, buffer = binding.name, stride = binding.stride, fields = binding.fields }
    }
```

The checker itself is short, and there's a second, smaller tool next to it.

```lilac
// file: src/Shaders/layout.lilac
using Standard
using Standard.C
using Standard.Collections
using SDL.C
using Gpu

/// A field's place in a storage buffer's element, found once (like
/// `glGetProgramResourceiv`) and checked against `T` then.
Field[T]: structure {
    offset: Uint32
}

/// One element of a storage buffer as the shader lays it out.
BufferLayout: structure {
    program: String
    buffer: String
    stride: Uint32
    fields: List[FieldInfo]

    field[T]: function (self: readonly BufferLayout, name: @byte_buffer) result: Field[T] {
        wanted: ValueShape = shape_of[T]()
        i: Int = 0
        loop if i < self.fields.get_count() {
            one: readonly FieldInfo = ref self.fields.read(i)
            if one.name == name {
                if not one.shape.fits(wanted) {
                    @panic($"{self.program}: `{self.buffer}.{name}` is a {one.shape} in the shader, not a {wanted}")
                }
                result = Field[T] { offset = one.offset }
                return
            }
            i += 1
        }
        @panic($"{self.program}: `{self.buffer}` has no field `{name}`")
    }
}

/// `count` elements in CPU-visible memory, written and read field by field.
Elements: structure {
    base: ref unknown
    stride: Uint32

    over: function (base: ref unknown, layout: readonly BufferLayout) Elements => Elements { base = base, stride = layout.stride }

    /// Writes `value` where the shader expects this field of element `index`.
    put[T]: function (self: Elements, index: Uint32, field: Field[T], value: T) nothing {
        @memcpy(self.address(index, field.offset), ref value as ref unknown, @size_of(T))
    }

    /// Reads this field of element `index` from memory the GPU filled.
    read[T]: function (self: Elements, index: Uint32, field: Field[T]) value: T {
        value = zeroed[T]()
        @memcpy(ref value as ref unknown, self.address(index, field.offset), @size_of(T))
    }

    private {
        address: function (self: Elements, index: Uint32, offset: Uint32) ref unknown =>
            @ptr_add(self.base, ((index * self.stride + offset) as Uint) as @bit_native)
    }
}

/// A buffer whose elements are laid out the way a shader says, for data
/// written field by field through `Elements` instead of a Lilac structure.
LaidOutBuffer: structure {
    handle: ref SDL_GPUBuffer
    stride: Uint32
    count: Uint32

    create: function (device: ref SDL_GPUDevice, layout: readonly BufferLayout, count: Uint32, usage: SDL_GPUBufferUsageFlags) buffer: LaidOutBuffer {
        info: SDL_GPUBufferCreateInfo { usage = usage, size = layout.stride * count, props = 0 }
        handle: ref SDL_GPUBuffer = ref SDL_CreateGPUBuffer(ref device, ref info)
        if is_null[SDL_GPUBuffer](ref handle) {
            die("SDL_CreateGPUBuffer")
        }
        buffer = LaidOutBuffer { handle = ref handle, stride = layout.stride, count = count }
    }

    region: function (self: LaidOutBuffer) SDL_GPUBufferRegion =>
        SDL_GPUBufferRegion { buffer = ref self.handle, offset = 0, size = self.stride * self.count }
}
```

```lilac
// file: src/Shaders/layout.lilac
/// Compares a Lilac structure with a shader's. A type's `describe` names its
/// fields; that is one line per field, and the only place the two are tied.
LayoutCheck: structure {
    base: @bit_native
    program: String
    buffer: String
    shader_fields: List[FieldInfo]
    seen: Int

    field[F]: function (self, name: @byte_buffer, value: ref F) nothing {
        offset: Uint = @i_sub_native(@ptr_to_address(ref value as ref unknown), self.base) as Uint
        wanted: ValueShape = shape_of[F]()
        i: Int = 0
        loop if i < self.shader_fields.get_count() {
            one: readonly FieldInfo = ref self.shader_fields.read(i)
            if one.name == name {
                if not one.shape.fits(wanted) {
                    @panic($"{self.program}: `{self.buffer}.{name}` is a {one.shape} in the shader and a {wanted} in Lilac")
                }
                if (one.offset as Uint) != offset {
                    @panic($"{self.program}: `{self.buffer}.{name}` is at byte {one.offset} in the shader and byte {offset} in Lilac")
                }
                self.seen += 1
                return
            }
            i += 1
        }
        @panic($"{self.program}: `{self.buffer}` has no field `{name}`")
    }
}

/// Panics unless `T` is what `binding` holds, byte for byte.
layout_matches[T]: function (program: readonly String, binding: ref BindingInfo) nothing {
    if binding.stride == 0 as Uint32 {
        @panic($"{program}: `{binding.name}` is not a storage buffer")
    }
    size: Uint32 = byte_size[T](1)
    if size != binding.stride {
        @panic($"{program}: `{binding.name}` has {binding.stride}-byte elements in the shader; this Lilac type is {size} bytes")
    }
    if @has_method(T, describe, function (ref T, ref LayoutCheck) nothing) {
        if binding.fields.get_count() == 0 as Int {
            @panic($"{program}: `{binding.name}` holds {binding.element} in the shader, not a structure")
        }
        sample: T = zeroed[T]()
        check: LayoutCheck {
            base = @ptr_to_address(ref sample as ref unknown)
            program = program
            buffer = binding.name
            shader_fields = binding.fields
            seen = 0
        }
        sample.describe(ref check)
        if check.seen != binding.fields.get_count() {
            @panic($"{program}: `{binding.name}` has {binding.fields.get_count()} fields in the shader; this Lilac type describes {check.seen}")
        }
    } else {
        // `shape_of` is a compile error for a structure with no `describe`.
        wanted: ValueShape = shape_of[T]()
        if binding.fields.get_count() > 0 {
            @panic($"{program}: `{binding.name}` holds a structure in the shader, not a {wanted}")
        }
        if not binding.element.fits(wanted) {
            @panic($"{program}: `{binding.name}` holds {binding.element}, not {wanted}")
        }
    }
}
```

`describe` is optional only for single values such as `StorageBuffer[Uint32]`.
A structure without one doesn't compile, because `shape_of` reaches its
`@compile_error`.

The first part of that file, `Field[T]`, `Elements` and `LaidOutBuffer`, is the
other direction: rather than a Lilac structure checked against a shader, a
buffer written field by field where the shader says, like OpenGL's
`glGetProgramResourceiv`. The engine doesn't use this path, because everything
it uploads has a structure, but it's what you want for a one-off debug buffer
or data reading back from a shader you don't own.

## Running a program

`dispatch` is deliberately simple. It checks readiness, pushes the uniforms,
begins a compute pass with this program's written resources, binds the rest,
dispatches and ends. The thread-group size comes from reflection, so callers
speak in texels and a shader can change `numthreads` freely.

```lilac
// file: src/Shaders/program.lilac
    /// Runs a compute program in its own pass (dependent dispatches need
    /// that), over `width` by `height` texels.
    dispatch: function (self, cmd: ref SDL_GPUCommandBuffer, width: Uint32, height: Uint32) nothing {
        self.dispatch_depth(ref cmd, width, height, 1)
    }

    /// Runs a compute program over a volume.
    dispatch_depth: function (self, cmd: ref SDL_GPUCommandBuffer, width: Uint32, height: Uint32, depth: Uint32) nothing {
        self.check_ready()
        stage: ref StageState = ref self.stages.get(0)
        self.push_uniforms(ref cmd, ref stage)
        pass: ref SDL_GPUComputePass = ref SDL_BeginGPUComputePass(
            ref cmd,
            ref first_or_null[SDL_GPUStorageTextureReadWriteBinding](ref stage.images),
            stage.images.get_count().to_uint32_wrapping(),
            ref first_or_null[SDL_GPUStorageBufferReadWriteBinding](ref stage.writes),
            stage.writes.get_count().to_uint32_wrapping()
        )
        SDL_BindGPUComputePipeline(ref pass, ref self.compute)
        if stage.samplers.get_count() > 0 {
            SDL_BindGPUComputeSamplers(ref pass, 0, ref stage.samplers.get(0), stage.samplers.get_count().to_uint32_wrapping())
        }
        if stage.reads.get_count() > 0 {
            SDL_BindGPUComputeStorageBuffers(ref pass, 0, ref stage.reads.get(0), stage.reads.get_count().to_uint32_wrapping())
        }
        x: Uint32 = stage.info.thread_x
        y: Uint32 = stage.info.thread_y
        z: Uint32 = stage.info.thread_z
        SDL_DispatchGPUCompute(ref pass, (width + x - 1) / x, (height + y - 1) / y, (depth + z - 1) / z)
        SDL_EndGPUComputePass(ref pass)
    }
```

```lilac
// file: src/Shaders/program.lilac
    /// Binds a graphics program and everything set on it, ready to draw.
    bind: function (self, cmd: ref SDL_GPUCommandBuffer, pass: ref SDL_GPURenderPass) nothing {
        self.check_ready()
        SDL_BindGPUGraphicsPipeline(ref pass, ref self.graphics)
        s: Int = 0
        loop if s < self.stages.get_count() {
            stage: ref StageState = ref self.stages.get(s)
            self.push_uniforms(ref cmd, ref stage)
            samplers: Uint32 = stage.samplers.get_count().to_uint32_wrapping()
            reads: Uint32 = stage.reads.get_count().to_uint32_wrapping()
            match stage.info.stage {
                .Vertex => {
                    if samplers > 0 {
                        SDL_BindGPUVertexSamplers(ref pass, 0, ref stage.samplers.get(0), samplers)
                    }
                    if reads > 0 {
                        SDL_BindGPUVertexStorageBuffers(ref pass, 0, ref stage.reads.get(0), reads)
                    }
                }
                .Fragment => {
                    if samplers > 0 {
                        SDL_BindGPUFragmentSamplers(ref pass, 0, ref stage.samplers.get(0), samplers)
                    }
                    if reads > 0 {
                        SDL_BindGPUFragmentStorageBuffers(ref pass, 0, ref stage.reads.get(0), reads)
                    }
                }
                .Compute => @trap()
            }
            s += 1
        }
    }
```

The private half does the searching and writes the bytes. `write_uniform` is
where the check against the shader's type happens, and it's why the panic
messages can be so specific.

```lilac
// file: src/Shaders/program.lilac
    private {
        write_uniform[T]: function (self, name: @byte_buffer, value: T, indexed: Bool, index: Uint32) nothing {
            found: Bool = false
            hash: Uint32 = hash_name(name)
            wanted: ValueShape = shape_of[T]()
            at: Cursor = Cursor.new()
            loop if self.next_field(hash, ref at) {
                stage: ref StageState = ref self.stages.get(at.stage)
                block: ref BlockInfo = ref stage.info.blocks.get(at.block)
                field: ref FieldInfo = ref block.fields.get(at.index - 1)
                if not field.shape.fits(wanted) {
                    @panic($"{self.name}: `{name}` is a {field.shape} in the shader, not a {wanted}")
                }
                if indexed != (field.count > 0) {
                    @panic($"{self.name}: `{name}` is {if field.count > 0 then "an array: use set_at" else "not an array: use set"}")
                }
                if indexed and index >= field.count {
                    @panic($"{self.name}: `{name}` has {field.count} elements, index {index} is past them")
                }
                @memcpy(stage.uniform_address(block.start + field.offset + index * field.stride), ref value as ref unknown, @size_of(T))
                field.was_set = true
                found = true
            }
            if not found {
                self.no_such(name, "constant buffer field")
            }
        }

        /// The next field hashed `hash`, in any stage's constant buffers.
        next_field: function (self, hash: Uint32, at: ref Cursor) found: Bool {
            found = false
            loop if at.stage < self.stages.get_count() {
                blocks: readonly List[BlockInfo] = ref self.stages.read(at.stage).info.blocks
                loop if at.block < blocks.get_count() {
                    fields: readonly List[FieldInfo] = ref blocks.read(at.block).fields
                    loop if at.index < fields.get_count() {
                        at.index += 1
                        if fields.read(at.index - 1).hash == hash {
                            found = true
                            return
                        }
                    }
                    at.block += 1
                    at.index = 0
                }
                at.stage += 1
                at.block = 0
            }
        }

        /// The next binding hashed `hash`, in any stage.
        next_binding: function (self, hash: Uint32, at: ref Cursor) found: Bool {
            found = false
            loop if at.stage < self.stages.get_count() {
                bindings: readonly List[BindingInfo] = ref self.stages.read(at.stage).info.bindings
                loop if at.index < bindings.get_count() {
                    at.index += 1
                    if bindings.read(at.index - 1).hash == hash {
                        found = true
                        return
                    }
                }
                at.stage += 1
                at.index = 0
            }
        }

        bind_buffer: function (self, name: @byte_buffer, stage: ref StageState, binding: ref BindingInfo, handle: ref SDL_GPUBuffer) nothing {
            slot: Int = (binding.slot as Uint).to_int_wrapping()
            match binding.class {
                .StorageRead => stage.reads.get(slot) = CPointer[SDL_GPUBuffer] { address = ref handle }
                .StorageWrite => {
                    written: SDL_GPUStorageBufferReadWriteBinding = zeroed[SDL_GPUStorageBufferReadWriteBinding]()
                    written.buffer = ref handle
                    stage.writes.get(slot) = written
                }
                .Sampled => self.wrong_class(name, "storage")
                .ImageWrite => self.wrong_class(name, "storage")
            }
            binding.was_set = true
        }
```

Errors list what the shader does declare, so a typo is a one-glance fix.
`check_ready` runs its loops once, and then a single flag makes it free for
the rest of the program's life.

```lilac
// file: src/Shaders/program.lilac
        /// Stops with everything the shader does declare, so a typo is a
        /// one-glance fix.
        no_such: function (self: readonly Program, name: @byte_buffer, what: @byte_buffer) nothing {
            list: String = String.new("")
            s: Int = 0
            loop if s < self.stages.get_count() {
                info: readonly ShaderInfo = ref self.stages.read(s).info
                b: Int = 0
                loop if b < info.blocks.get_count() {
                    block: readonly BlockInfo = ref info.blocks.read(b)
                    f: Int = 0
                    loop if f < block.fields.get_count() {
                        list.add($" {block.fields.read(f).name}")
                        f += 1
                    }
                    b += 1
                }
                b = 0
                loop if b < info.bindings.get_count() {
                    list.add($" {info.bindings.read(b).name}")
                    b += 1
                }
                s += 1
            }
            @panic($"{self.name} has no {what} called `{name}`; it declares:{list}")
        }

        wrong_class: function (self: readonly Program, name: @byte_buffer, call: @byte_buffer) nothing {
            @panic($"{self.name}: `{name}` is not something `{call}` can set")
        }

        /// OpenGL would read zeros from whatever was forgotten; this stops.
        check_ready: function (self) nothing {
            if self.ready {
                return
            }
            s: Int = 0
            loop if s < self.stages.get_count() {
                info: readonly ShaderInfo = ref self.stages.read(s).info
                b: Int = 0
                loop if b < info.blocks.get_count() {
                    block: readonly BlockInfo = ref info.blocks.read(b)
                    f: Int = 0
                    loop if f < block.fields.get_count() {
                        if not block.fields.read(f).was_set {
                            @panic($"{self.name}: nothing has set `{block.fields.read(f).name}`")
                        }
                        f += 1
                    }
                    b += 1
                }
                b = 0
                loop if b < info.bindings.get_count() {
                    if not info.bindings.read(b).was_set {
                        @panic($"{self.name}: nothing has bound `{info.bindings.read(b).name}`")
                    }
                    b += 1
                }
                s += 1
            }
            self.ready = true
        }

        push_uniforms: function (self, cmd: ref SDL_GPUCommandBuffer, stage: ref StageState) nothing {
            b: Int = 0
            loop if b < stage.info.blocks.get_count() {
                block: readonly BlockInfo = ref stage.info.blocks.read(b)
                data: ref unknown = stage.uniform_address(block.start)
                match stage.info.stage {
                    .Compute => SDL_PushGPUComputeUniformData(ref cmd, block.slot, data, block.size)
                    .Vertex => SDL_PushGPUVertexUniformData(ref cmd, block.slot, data, block.size)
                    .Fragment => SDL_PushGPUFragmentUniformData(ref cmd, block.slot, data, block.size)
                }
                b += 1
            }
        }
    }
}
```

## What it costs

Measured on a real frame with 65 by-name calls: **4.3 µs in Release**, about
1.2 ms in Debug. The Debug figure is a good reason to keep a release build
handy when you measure. The cost in Release is lost in the noise of a single
dispatch. Hashing a short string and scanning a list of a dozen entries is
just not much work, which is why this design doesn't need caching handles or
a generated accessor per field.
