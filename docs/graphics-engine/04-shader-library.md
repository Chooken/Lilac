# 4. Hot reload and shipping without a compiler

Two things make a shader system pleasant over the long run. In development you
want to save a file and see the result without restarting. And in the shipped
game you don't want to carry a 30 MB compiler, or wait for it.

Both come out of the same design. `ShaderInfo` is plain data, so it can be
produced by compiling or by reading a file, and the rest of the engine can't
tell which happened.

| | Debug build | Release build |
| --- | --- | --- |
| Where shaders come from | Compiled from `shaders/*.slang` at startup, about 49 ms each | Read from `assets/shaders/*.spv` or `.msl` |
| Needs Slang | Yes | No: it's not even imported |
| Hot reload | Yes | No |
| Executable | About 3.7 MB | About 730 KB |

## One constant decides

```lilac
// file: src/Shaders/library.lilac
using Standard
using Standard.C
using Standard.Collections
using Standard.Heap
using Standard.Io
using SDL.C
using Slang.C
using Gpu

/// Debug builds compile shaders themselves, like OpenGL. Release builds read
/// the cooked files, so they ship without Slang.
LIVE_SHADERS: Bool => @builtin.Build.mode == .Debug
```

`LIVE_SHADERS` is a `=>` constant over `@builtin.Build.mode`, and that's enough
to remove Slang from a Release build. Lilac lowers only the live arm of an `if`
on a constant, so the Release program has no call to `Compile.compile`, dead
code removal drops the Slang externs, and the linker never adds an import for
`slang.dll`. No conditional compilation and no separate build configuration
were needed. Every arm is still type-checked, so a Release-only path can't rot.

## The library

`ShaderLibrary` owns every program. Each is allocated once on the heap and
never moves, so a pass can hold a `ref Program` for its whole life, and a
reload can swap what's inside.

```lilac
// file: src/Shaders/library.lilac
/// Every program of one device, and how they are loaded.
ShaderLibrary: structure {
    device: ref SDL_GPUDevice
    is_metal: Bool
    session: ref SlangSession
    programs: List[CPointer[Program]]
    next_check: Uint64
    include_stamp: SDL_Time

    create: function (device: ref SDL_GPUDevice) library: ShaderLibrary {
        library = ShaderLibrary {
            device = ref device
            is_metal = (SDL_GetGPUShaderFormats(ref device) as Uint32).to_bits().intersects((SDL_GPU_SHADERFORMAT_MSL as Uint32).to_bits())
            session = ref null[SlangSession]()
            programs = List[CPointer[Program]].new()
            next_check = 0
            include_stamp = 0
        }
        if LIVE_SHADERS {
            library.session = ref spCreateSession(CString { data = ref null[CChar]() })
            library.include_stamp = newest_include()
        }
    }

    /// Releases every program's pipeline and frees the programs.
    release: function (self) nothing {
        i: Int = 0
        loop if i < self.programs.get_count() {
            program: ref Program = ref self.programs.get(i).address
            if program.stages.get_count() == 1 as Int {
                SDL_ReleaseGPUComputePipeline(ref self.device, ref program.compute)
            } else {
                SDL_ReleaseGPUGraphicsPipeline(ref self.device, ref program.graphics)
            }
            get_default_allocator().destroy[Program](ref program)
            i += 1
        }
        self.programs = List[CPointer[Program]].new()
    }

    /// Debug builds: writes every shader in `shaders/`, for both backends,
    /// to `assets/shaders`, where Release builds read them.
    cook_all: function (self) nothing {
        if LIVE_SHADERS {
            if not SDL_CreateDirectory(CString.literal("assets/shaders\x00")) {
                die("SDL_CreateDirectory")
            }
            count: CInt = 0
            names: ref CString = ref SDL_GlobDirectory(CString.literal("shaders\x00"), CString.literal("*.slang\x00"), 0x0, ref count)
            i: Int = 0
            loop if i < (count as Int) {
                file: String = $"{@ptr_add(ref names as ref unknown, (i * (@size_of(CString) as Int)) as @bit_native) as ref CString}"
                i += 1
                if is_entry_file(file) {
                    name: String = file.replacing(".slang", "")
                    self.cook_one(name, .Spirv, "spv")
                    self.cook_one(name, .Metal, "msl")
                }
            }
            SDL_free(ref names as ref unknown)
        }
    }
```

You may wonder why `programs` is a `List[CPointer[Program]]` instead of a
`List[ref Program]`. A generic argument can't be a reference (`E010`), so a
reference goes in a list wrapped in a structure, which is what `CPointer` is.

`cook_all` asks SDL for every file in `shaders/` with `SDL_GlobDirectory` and
compiles each one for both backends. It works on any machine, so macOS's
shaders can be produced on Windows, and vice versa.

## Reloading

Once per 300 ms, a Debug build looks at modification times. This polls the
disk, and it does so because it's simpler than a file-watching library and
costs a few `stat` calls.

```lilac
// file: src/Shaders/library.lilac
    /// Debug builds: recompiles what changed on disk. A program keeps its
    /// old pipeline when the new code does not compile or changed its
    /// interface, and says why.
    reload_changed: function (self) nothing {
        if LIVE_SHADERS {
            now: Uint64 = SDL_GetTicks()
            if now < self.next_check {
                return
            }
            self.next_check = now + 300
            includes: SDL_Time = newest_include()
            forced: Bool = includes != self.include_stamp
            self.include_stamp = includes
            i: Int = 0
            loop if i < self.programs.get_count() {
                self.reload(ref self.programs.get(i).address, forced)
                i += 1
            }
        }
    }
```

If any shared include changed, every program is recompiled, because tracking
which shader includes which isn't worth the bookkeeping for something that
takes half a second.

Then the factories. `compute` and `graphics` both take shader names and do all
the wiring from reflection, so there's nothing to fill in by hand.

```lilac
// file: src/Shaders/library.lilac
    /// `name` is a file in `shaders/` without `.slang`: `"Cascade.comp"`.
    compute: function (self, name: @byte_buffer) program: ref Program {
        info: ShaderInfo = self.load(String.new(name)) else {
            Standard.Process.exit(0x1)
            @trap()
        }
        stages: List[StageState] = List[StageState].new()
        stages.add(StageState.new(info))
        program = ref self.register(Program {
            name = String.new(name)
            device = ref self.device
            stages = stages
            compute = ref make_compute(ref self.device, stages.read(0).info)
            graphics = ref null[SDL_GPUGraphicsPipeline]()
            desc = no_graphics()
            ready = false
        })
    }

    /// Links a vertex and a fragment shader. Names may be set in either.
    graphics: function (self, vertex: @byte_buffer, fragment: @byte_buffer, desc: GraphicsDesc) program: ref Program {
        vertex_info: ShaderInfo = self.load(String.new(vertex)) else {
            Standard.Process.exit(0x1)
            @trap()
        }
        fragment_info: ShaderInfo = self.load(String.new(fragment)) else {
            Standard.Process.exit(0x1)
            @trap()
        }
        stages: List[StageState] = List[StageState].new()
        stages.add(StageState.new(vertex_info))
        stages.add(StageState.new(fragment_info))
        program = ref self.register(Program {
            name = $"{vertex}+{fragment}"
            device = ref self.device
            stages = stages
            compute = ref null[SDL_GPUComputePipeline]()
            graphics = ref make_graphics(ref self.device, stages.read(0).info, stages.read(1).info, desc)
            desc = desc
            ready = false
        })
    }
```

The rest of the library's private part is where the reload decision happens.
Read `reload` closely, because the order matters:

1. Compile every stage.
2. If anything failed, print why and **keep the old pipeline**. A typo in a
   shader doesn't kill the running game. You fix it and save again.
3. Check that the interface can be swapped (next section).
4. Copy every value and binding across, by name.
5. Replace the pipeline.

```lilac
// file: src/Shaders/library.lilac
    private {
        register: function (self, program: Program) stored: ref Program {
            stored = ref get_default_allocator().create[Program](program)
            self.programs.add(CPointer[Program] { address = ref stored })
            s: Int = 0
            loop if s < stored.stages.get_count() {
                stored.stages.get(s).stamp = stamp_of(stored.stages.read(s).info.name)
                s += 1
            }
        }

        cook_one: function (self, name: readonly String, target: Compile.CompileTarget, extension: @byte_buffer) nothing {
            problems: Problems = Problems.new()
            info: ShaderInfo = Compile.compile(ref self.session, name, target, ref problems)
            if problems.any() {
                problems.show()
                Standard.Process.exit(0x1)
            }
            cooked: ByteWriter = cook_info(info)
            path: List[CChar] = c_text($"assets/shaders/{name}.{extension}")
            data: UnsafeSlice[Uint8] = cooked.bytes.get_unsafe_slice()
            if not SDL_SaveFile(as_cstring(ref path), ref data.base() as ref unknown, cooked.bytes.get_count().to_uint_wrapping()) {
                die("SDL_SaveFile")
            }
        }

        reload: function (self, program: ref Program, forced: Bool) nothing {
            changed: Bool = forced
            s: Int = 0
            loop if s < program.stages.get_count() {
                if stamp_of(program.stages.read(s).info.name) != program.stages.read(s).stamp {
                    changed = true
                }
                s += 1
            }
            if not changed {
                return
            }
            problems: Problems = Problems.new()
            fresh: List[StageState] = List[StageState].new()
            s = 0
            loop if s < program.stages.get_count() {
                name: String = program.stages.read(s).info.name
                stage: StageState = StageState.new(Compile.compile(ref self.session, name, if self.is_metal then .Metal else .Spirv, ref problems))
                if not problems.any() {
                    same_interface(program.stages.read(s).info, stage.info, ref problems)
                }
                stage.stamp = stamp_of(name)
                program.stages.get(s).stamp = stage.stamp
                fresh.add(stage)
                s += 1
            }
            if problems.any() {
                problems.show()
                return
            }
            s = 0
            loop if s < fresh.get_count() {
                fresh.get(s).take_values_of(ref program.stages.get(s))
                s += 1
            }
            if fresh.get_count() == 1 as Int {
                SDL_ReleaseGPUComputePipeline(ref self.device, ref program.compute)
                program.compute = ref make_compute(ref self.device, fresh.read(0).info)
            } else {
                SDL_ReleaseGPUGraphicsPipeline(ref self.device, ref program.graphics)
                program.graphics = ref make_graphics(ref self.device, fresh.read(0).info, fresh.read(1).info, program.desc)
            }
            program.stages = fresh
            print_error($"reloaded {program.name}\n")
        }

        load: function (self, name: String) info: ShaderInfo else nothing {
            if LIVE_SHADERS {
                problems: Problems = Problems.new()
                info = Compile.compile(ref self.session, name, if self.is_metal then .Metal else .Spirv, ref problems)
                if problems.any() {
                    problems.show()
                    fail
                }
            } else {
                cooked: ShaderInfo = read_cooked($"assets/shaders/{name}.{if self.is_metal then "msl" else "spv"}") else {
                    print_error($"cannot read the cooked shader {name}: {SDL_GetError()}\n")
                    fail
                }
                info = cooked
            }
        }
    }
}
```

```lilac
// file: src/Shaders/library.lilac
/// `shaders/<file>` holds an entry point rather than shared code.
is_entry_file: function (file: readonly String) Bool =>
    file.ends_with(".comp.slang") or file.ends_with(".vert.slang") or file.ends_with(".frag.slang")

/// When `shaders/<name>.slang` last changed; 0 when it cannot be read.
stamp_of: function (name: readonly String) stamp: SDL_Time {
    stamp = 0
    path: List[CChar] = c_text($"shaders/{name}.slang")
    info: SDL_PathInfo = zeroed[SDL_PathInfo]()
    if SDL_GetPathInfo(as_cstring(ref path), ref info) {
        stamp = info.modify_time
    }
}

/// The newest change among the shared files, which every program may include.
newest_include: function () newest: SDL_Time {
    newest = 0
    count: CInt = 0
    names: ref CString = ref SDL_GlobDirectory(CString.literal("shaders\x00"), CString.literal("*.slang\x00"), 0x0, ref count)
    i: Int = 0
    loop if i < (count as Int) {
        file: String = $"{@ptr_add(ref names as ref unknown, (i * (@size_of(CString) as Int)) as @bit_native) as ref CString}"
        i += 1
        if not is_entry_file(file) {
            newest = newest.max(stamp_of(file.replacing(".slang", "")))
        }
    }
    SDL_free(ref names as ref unknown)
}
```

## Building pipelines from reflection

SDL wants to know how many of each kind of resource a shader has, and that's
exactly what reflection counted. Filling in a pipeline by hand is the classic
place for a mismatch, and here there's no hand involved.

```lilac
// file: src/Shaders/library.lilac
no_graphics: function () GraphicsDesc => GraphicsDesc {
    colors = List[SDL_GPUTextureFormat].new()
    blend = .Opaque
    depth = SDL_GPU_TEXTUREFORMAT_INVALID
    depth_test = false
    depth_write = false
}

/// Fills in what SDL_GPU wants to know about a shader from its reflection.
make_compute: function (device: ref SDL_GPUDevice, info: readonly ShaderInfo) pipeline: ref SDL_GPUComputePipeline {
    entry: List[CChar] = c_text(info.entry)
    create: SDL_GPUComputePipelineCreateInfo = zeroed[SDL_GPUComputePipelineCreateInfo]()
    create.code_size = info.code.get_count().to_uint_wrapping()
    create.code = ref info.code.get_unsafe_slice().base()
    create.entrypoint = as_cstring(ref entry)
    create.format = info.format
    create.num_samplers = info.count_of(.Sampled)
    create.num_readonly_storage_buffers = info.count_of(.StorageRead)
    create.num_readwrite_storage_textures = info.count_of(.ImageWrite)
    create.num_readwrite_storage_buffers = info.count_of(.StorageWrite)
    create.num_uniform_buffers = info.blocks.get_count().to_uint32_wrapping()
    create.threadcount_x = info.thread_x
    create.threadcount_y = info.thread_y
    create.threadcount_z = info.thread_z
    pipeline = ref SDL_CreateGPUComputePipeline(ref device, ref create)
    if is_null[SDL_GPUComputePipeline](ref pipeline) {
        die($"creating {info.name}")
    }
}

make_shader: function (device: ref SDL_GPUDevice, info: readonly ShaderInfo) shader: ref SDL_GPUShader {
    entry: List[CChar] = c_text(info.entry)
    create: SDL_GPUShaderCreateInfo = zeroed[SDL_GPUShaderCreateInfo]()
    create.code_size = info.code.get_count().to_uint_wrapping()
    create.code = ref info.code.get_unsafe_slice().base()
    create.entrypoint = as_cstring(ref entry)
    create.format = info.format
    match info.stage {
        .Vertex => create.stage = SDL_GPU_SHADERSTAGE_VERTEX
        .Fragment => create.stage = SDL_GPU_SHADERSTAGE_FRAGMENT
        .Compute => @trap()
    }
    create.num_samplers = info.count_of(.Sampled)
    create.num_storage_buffers = info.count_of(.StorageRead)
    create.num_uniform_buffers = info.blocks.get_count().to_uint32_wrapping()
    shader = ref SDL_CreateGPUShader(ref device, ref create)
    if is_null[SDL_GPUShader](ref shader) {
        die($"creating {info.name}")
    }
}

make_graphics: function (device: ref SDL_GPUDevice, vertex: readonly ShaderInfo, fragment: readonly ShaderInfo, desc: readonly GraphicsDesc) pipeline: ref SDL_GPUGraphicsPipeline {
    targets: List[SDL_GPUColorTargetDescription] = List[SDL_GPUColorTargetDescription].new()
    i: Int = 0
    loop if i < desc.colors.get_count() {
        one: SDL_GPUColorTargetDescription = zeroed[SDL_GPUColorTargetDescription]()
        one.format = desc.colors.read(i)
        match desc.blend {
            .Opaque => {}
            .Premultiplied => {
                one.blend_state.enable_blend = true
                one.blend_state.src_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE
                one.blend_state.dst_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA
                one.blend_state.color_blend_op = SDL_GPU_BLENDOP_ADD
                one.blend_state.src_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE
                one.blend_state.dst_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA
                one.blend_state.alpha_blend_op = SDL_GPU_BLENDOP_ADD
            }
            .Additive => {
                one.blend_state.enable_blend = true
                one.blend_state.src_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE
                one.blend_state.dst_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE
                one.blend_state.color_blend_op = SDL_GPU_BLENDOP_ADD
                one.blend_state.src_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE
                one.blend_state.dst_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE
                one.blend_state.alpha_blend_op = SDL_GPU_BLENDOP_ADD
            }
        }
        targets.add(one)
        i += 1
    }
    vertex_shader: ref SDL_GPUShader = ref make_shader(ref device, vertex)
    fragment_shader: ref SDL_GPUShader = ref make_shader(ref device, fragment)
    create: SDL_GPUGraphicsPipelineCreateInfo = zeroed[SDL_GPUGraphicsPipelineCreateInfo]()
    create.vertex_shader = ref vertex_shader
    create.fragment_shader = ref fragment_shader
    create.primitive_type = SDL_GPU_PRIMITIVETYPE_TRIANGLELIST
    create.target_info.color_target_descriptions = ref first_or_null[SDL_GPUColorTargetDescription](ref targets)
    create.target_info.num_color_targets = targets.get_count().to_uint32_wrapping()
    if desc.depth != SDL_GPU_TEXTUREFORMAT_INVALID {
        create.target_info.depth_stencil_format = desc.depth
        create.target_info.has_depth_stencil_target = true
        create.depth_stencil_state.compare_op = SDL_GPU_COMPAREOP_LESS
        create.depth_stencil_state.enable_depth_test = desc.depth_test
        create.depth_stencil_state.enable_depth_write = desc.depth_write
    }
    pipeline = ref SDL_CreateGPUGraphicsPipeline(ref device, ref create)
    if is_null[SDL_GPUGraphicsPipeline](ref pipeline) {
        die($"linking {vertex.name} with {fragment.name}")
    }
    SDL_ReleaseGPUShader(ref device, ref vertex_shader)
    SDL_ReleaseGPUShader(ref device, ref fragment_shader)
}
```

## Cooked files

The format is as boring as possible: little-endian 32-bit words, and
length-prefixed bytes.

```lilac
// file: src/Shaders/cook.lilac
using Standard
using Standard.C
using Standard.Collections
using SDL.C
using Gpu

/// Change when the format below changes: old files then fail to load.
COOKED_VERSION: Uint32 => 1 as Uint32

/// Little-endian, like every target this engine has.
ByteWriter: structure {
    bytes: List[Uint8]

    u32: function (self, value: Uint32) nothing {
        bits: Bits32 = value.to_bits()
        self.bytes.add(bits.intersection(0xFF as Bits32).to_uint32().to_uint8_wrapping())
        self.bytes.add(bits.shift_right(8).intersection(0xFF as Bits32).to_uint32().to_uint8_wrapping())
        self.bytes.add(bits.shift_right(16).intersection(0xFF as Bits32).to_uint32().to_uint8_wrapping())
        self.bytes.add(bits.shift_right(24).to_uint32().to_uint8_wrapping())
    }

    text: function (self, value: readonly String) nothing {
        utf8: List[Uint8] = List[Uint8].new()
        view: StringByteView = value.bytes()
        loop if view.next() -> byte: Byte {
            utf8.add(byte)
        }
        self.blob(utf8)
    }

    blob: function (self, data: readonly List[Uint8]) nothing {
        self.u32(to_u32(data.get_count()))
        i: Int = 0
        loop if i < data.get_count() {
            self.bytes.add(data.read(i))
            i += 1
        }
    }
}

ByteReader: structure {
    base: ref unknown
    size: Uint
    at: Uint

    u32: function (self) value: Uint32 {
        value = 0
        self.need(4)
        @memcpy(ref value as ref unknown, @ptr_add(self.base, self.at as @bit_native), 0x4)
        self.at += 4
    }

    text: function (self) value: String {
        count: Uint = self.u32() as Uint
        self.need(count)
        value = String.new(@byte_buffer_from(@ptr_add(self.base, self.at as @bit_native) as ref @bit8, count as @bit_native))
        self.at += count
    }

    blob: function (self) value: List[Uint8] {
        count: Uint = self.u32() as Uint
        self.need(count)
        value = List[Uint8].new()
        n: Uint = 0
        loop if n < count {
            value.add(@ptr_add(self.base, (self.at + n) as @bit_native) as ref Uint8)
            n += 1
        }
        self.at += count
    }

    /// Panics unless `bytes` more bytes are there.
    check: function (self: readonly ByteReader, bytes: Uint) nothing {
        self.need(bytes)
    }

    private {
        need: function (self: readonly ByteReader, bytes: Uint) nothing {
            if self.at + bytes > self.size {
                @panic("a cooked shader file ends early: cook the shaders again")
            }
        }
    }
}
```

```lilac
// file: src/Shaders/cook.lilac
write_fields: function (out: ref ByteWriter, fields: readonly List[FieldInfo]) nothing {
    out.u32(to_u32(fields.get_count()))
    i: Int = 0
    loop if i < fields.get_count() {
        one: readonly FieldInfo = ref fields.read(i)
        out.text(one.name)
        out.u32(@tag(one.shape.kind))
        out.u32(one.shape.components)
        out.u32(one.offset)
        out.u32(one.count)
        out.u32(one.stride)
        i += 1
    }
}

read_fields: function (input: ref ByteReader) fields: List[FieldInfo] {
    fields = List[FieldInfo].new()
    remaining: Uint32 = input.u32()
    loop if remaining > 0 {
        name: String = input.text()
        kind: Uint32 = input.u32()
        components: Uint32 = input.u32()
        offset: Uint32 = input.u32()
        count: Uint32 = input.u32()
        stride: Uint32 = input.u32()
        fields.add(FieldInfo { hash = hash_string(name), name = name, shape = ValueShape { kind = @from_tag(ScalarKind, kind), components = components }, offset = offset, count = count, stride = stride, was_set = false })
        remaining -= 1
    }
}

/// A shader's code and reflection as one file's bytes.
cook_info: function (info: readonly ShaderInfo) out: ByteWriter {
    out = ByteWriter { bytes = List[Uint8].new() }
    out.u32(COOKED_VERSION)
    out.text(info.name)
    out.u32(@tag(info.stage))
    out.u32(info.format)
    out.text(info.entry)
    out.blob(info.code)
    out.u32(info.uniform_bytes)
    out.u32(info.thread_x)
    out.u32(info.thread_y)
    out.u32(info.thread_z)
    out.u32(to_u32(info.blocks.get_count()))
    i: Int = 0
    loop if i < info.blocks.get_count() {
        block: readonly BlockInfo = ref info.blocks.read(i)
        out.text(block.name)
        out.u32(block.slot)
        out.u32(block.size)
        out.u32(block.start)
        write_fields(ref out, block.fields)
        i += 1
    }
    out.u32(to_u32(info.bindings.get_count()))
    i = 0
    loop if i < info.bindings.get_count() {
        binding: readonly BindingInfo = ref info.bindings.read(i)
        out.text(binding.name)
        out.u32(@tag(binding.class))
        out.u32(binding.slot)
        out.u32(@tag(binding.texture_kind))
        out.u32(binding.format.to_uint32_wrapping())
        out.u32(binding.stride)
        out.u32(@tag(binding.element.kind))
        out.u32(binding.element.components)
        write_fields(ref out, binding.fields)
        i += 1
    }
}

read_cooked: function (path: readonly String) info: ShaderInfo else nothing {
    c_path: List[CChar] = c_text(path)
    size: Uint = 0
    data: ref unknown = SDL_LoadFile(as_cstring(ref c_path), ref size)
    if @ptr_to_address(data) == 0x0 {
        fail
    }
    input: ByteReader { base = data, size = size, at = 0 }
    if input.u32() != COOKED_VERSION {
        @panic($"{path} is from another version of the engine: cook the shaders again")
    }
    info = ShaderInfo {
        name = input.text()
        stage = @from_tag(Stage, input.u32())
        format = input.u32()
        entry = input.text()
        code = input.blob()
        blocks = List[BlockInfo].new()
        bindings = List[BindingInfo].new()
        uniform_bytes = input.u32()
        thread_x = input.u32()
        thread_y = input.u32()
        thread_z = input.u32()
    }
    blocks: Uint32 = input.u32()
    loop if blocks > 0 {
        name: String = input.text()
        slot: Uint32 = input.u32()
        block_size: Uint32 = input.u32()
        start: Uint32 = input.u32()
        info.blocks.add(BlockInfo { name = name, slot = slot, size = block_size, start = start, fields = read_fields(ref input) })
        blocks -= 1
    }
    bindings: Uint32 = input.u32()
    loop if bindings > 0 {
        name: String = input.text()
        class: BindingClass = @from_tag(BindingClass, input.u32())
        slot: Uint32 = input.u32()
        kind: TextureKind = @from_tag(TextureKind, input.u32())
        format: SDL_GPUTextureFormat = input.u32().to_int32_wrapping()
        stride: Uint32 = input.u32()
        element_kind: ScalarKind = @from_tag(ScalarKind, input.u32())
        components: Uint32 = input.u32()
        info.bindings.add(BindingInfo {
            hash = hash_string(name)
            name = name
            class = class
            slot = slot
            texture_kind = kind
            format = format
            stride = stride
            element = ValueShape { kind = element_kind, components = components }
            fields = read_fields(ref input)
            was_set = false
            checked_type = 0x0
        })
        bindings -= 1
    }
    SDL_free(data)
}
```

Bump `COOKED_VERSION` whenever the format changes, so that an old file gives a
clear error instead of nonsense.

A cooked shader carries its full reflection, so a Release build still has
every name, and every check in the previous chapter still runs. The by-name
API is exactly the same code. The pictures from Release and Debug builds were
compared while building this engine and came out **byte-identical**, so
there's no second code path to go wrong.

## What a reload may change

Some edits can be applied to a running game, and others can't.

A **constant buffer** may be rearranged however you like. `set` finds fields by
name, so a new field order means nothing, as long as the same names with the
same types exist. Adding a field isn't allowed, since nothing would set it.

A **storage buffer's element** can't change at all, because its layout is a
Lilac structure compiled into the running program.

```lilac
// file: src/Shaders/cook.lilac
/// Whether a new compile of a shader can take the old one's place while the
/// game runs. A constant buffer may be rearranged, since `set` looks fields
/// up by name. A storage buffer may not: its layout is a Lilac structure
/// compiled into the game.
same_interface: function (old: readonly ShaderInfo, new: readonly ShaderInfo, problems: ref Problems) nothing {
    if old.bindings.get_count() != new.bindings.get_count() {
        problems.add($"{new.name}: its resources changed; restart to use it")
        return
    }
    i: Int = 0
    loop if i < old.bindings.get_count() {
        a: readonly BindingInfo = ref old.bindings.read(i)
        at: Int = 0
        match_at: Int = -1
        loop if at < new.bindings.get_count() {
            if new.bindings.read(at).name == a.name {
                match_at = at
            }
            at += 1
        }
        if match_at < 0 {
            problems.add($"{new.name}: `{a.name}` is gone; restart to use it")
            return
        }
        b: readonly BindingInfo = ref new.bindings.read(match_at)
        if a.class != b.class or a.texture_kind != b.texture_kind or a.format != b.format or a.stride != b.stride {
            problems.add($"{new.name}: `{a.name}` changed kind or size; restart to use it")
            return
        }
        if not same_fields(a.fields, b.fields, true) {
            problems.add($"{new.name}: the elements of `{a.name}` changed; restart to use it")
            return
        }
        i += 1
    }
    if old.blocks.get_count() != new.blocks.get_count() {
        problems.add($"{new.name}: its constant buffers changed; restart to use it")
        return
    }
    i = 0
    loop if i < old.blocks.get_count() {
        if not same_fields(old.blocks.read(i).fields, new.blocks.read(i).fields, false) {
            problems.add($"{new.name}: the fields of `{old.blocks.read(i).name}` changed; restart to use it")
            return
        }
        i += 1
    }
}

same_fields: function (a: readonly List[FieldInfo], b: readonly List[FieldInfo], offsets_matter: Bool) same: Bool {
    same = a.get_count() == b.get_count()
    i: Int = 0
    loop if same and i < a.get_count() {
        one: readonly FieldInfo = ref a.read(i)
        found: Bool = false
        j: Int = 0
        loop if j < b.get_count() {
            other: readonly FieldInfo = ref b.read(j)
            if other.name == one.name and other.shape.fits(one.shape) and other.count == one.count and (not offsets_matter or other.offset == one.offset) {
                found = true
            }
            j += 1
        }
        same = found
        i += 1
    }
}
```

When a change can't be applied, you get a message saying to restart, and the
old pipeline stays. In practice nearly every edit you make while tuning, like
constants, maths or the order of operations, reloads fine.

## Try it

Add this anywhere that runs once per frame:

```lilac
library.reload_changed()
```

The `Engine` object in chapter 22 does this for you. With a game running in
Debug, edit a shader's maths and save. In under a second the console prints
`reloaded Fog.comp` and the picture changes. Then break the shader with a typo,
save again, and notice that the picture stays as it was while the console
shows Slang's error.
