# 2. A thin layer over SDL_GPU

SDL_GPU is the right base for this engine, and it helps to be clear why.
It gives you compute shaders, storage buffers and storage textures on
Vulkan, Metal and D3D12 from one C API, and it does the barriers for you.
The engine is nearly all compute, so that is exactly the slice of a modern
graphics API it needs. In exchange, some things are missing, and you should
know what they are before you design around them:

| SDL_GPU has no | Which means |
| --- | --- |
| Bindless resources | One atlas and big buffers, not a texture per sprite |
| Timestamp queries | Passes are timed by running them alone (chapter 21) |
| Ray tracing or mesh shaders | Not wanted here: the engine traces its own 2D rays |
| Automatic barriers *inside* a compute pass | One compute pass per dependent dispatch |

That last one shapes the code. SDL synchronizes resources between passes,
not within one, so if one dispatch reads what another wrote, they must be
separate compute passes. The engine simply starts a new compute pass for
every dispatch. Beginning a pass costs almost nothing compared to the
dispatch itself.

There are other rules worth having in one place, because each cost a debugging
session when it was first met:

- Each stage's resources live in fixed descriptor sets, as the next chapter
  shows.
- `first_vertex` and `first_instance` must be 0 if the shader reads
  `SV_VertexID` or `SV_InstanceID`.
- A render pass takes at most 4 colour targets.
- A texture can't be `SAMPLER` and `COMPUTE_STORAGE_READ` at once.
- A texture you blit from needs `SAMPLER` usage, and one you blit to needs
  `COLOR_TARGET`.
- The swapchain can only be acquired on the thread that owns the window.
- Formats every driver guarantees as storage images: RGBA8 UNORM and SNORM,
  RGBA16F, R32F, RG32F, RGBA32F and RGBA8/16 UINT/INT. **R16F and RG16F are
  not on that list**, and R32F is not filterable everywhere. The G-buffer's
  formats below come from these rules.

## Vectors

The GPU reads your structures byte by byte, so these have to be laid out the
way Slang lays out `float2`, `float4` and so on. In Lilac that takes no
effort, because a `structure` is the C struct with the same fields in the
same order. There are no surprises from field reordering, and no annotations.

```lilac
// file: src/Gpu/math.lilac
using Standard

Vec2: structure {
    x: Float32
    y: Float32

    of: function (x: Float32, y: Float32) Vec2 => Vec2 { x = x, y = y }

    @add: function (a: Vec2, b: Vec2) Vec2 => Vec2 { x = a.x + b.x, y = a.y + b.y }
    @sub: function (a: Vec2, b: Vec2) Vec2 => Vec2 { x = a.x - b.x, y = a.y - b.y }
    @mul: function (a: Vec2, s: Float32) Vec2 => Vec2 { x = a.x * s, y = a.y * s }

    dot: function (self: Vec2, other: Vec2) Float32 => self.x * other.x + self.y * other.y
    length: function (self: Vec2) Float32 => self.dot(self).sqrt()
}

Vec3: structure {
    x: Float32
    y: Float32
    z: Float32

    of: function (x: Float32, y: Float32, z: Float32) Vec3 => Vec3 { x = x, y = y, z = z }
}

Vec4: structure {
    x: Float32
    y: Float32
    z: Float32
    w: Float32

    of: function (x: Float32, y: Float32, z: Float32, w: Float32) Vec4 => Vec4 { x = x, y = y, z = z, w = w }
}

Int2: structure {
    x: Int32
    y: Int32

    of: function (x: Int, y: Int) Int2 => Int2 { x = x.to_int32_wrapping(), y = y.to_int32_wrapping() }
}

Int3: structure {
    x: Int32
    y: Int32
    z: Int32
}

Int4: structure {
    x: Int32
    y: Int32
    z: Int32
    w: Int32
}

Uint2: structure {
    x: Uint32
    y: Uint32
}

Uint3: structure {
    x: Uint32
    y: Uint32
    z: Uint32
}

Uint4: structure {
    x: Uint32
    y: Uint32
    z: Uint32
    w: Uint32
}

to_u32: function (value: Int) Uint32 => value.to_uint32_wrapping()
to_i32: function (value: Int) Int32 => value.to_int32_wrapping()
to_f32: function (value: Int) Float32 => value.to_float32_rounded()
```

There is one trap, and it is on the shader side. A `float3` in a storage
buffer is 12 bytes but aligned to 16 in some layouts, so `Vec3` plus a
trailing float can read correctly on one backend and not another. The engine
uses `float4` in everything it uploads, and the next chapter's reflection
check would refuse a mismatch anyway. Constant buffers are different, since
the `Program` type places each value at its reflected offset, and there you
can write `float3` freely.

`Vec2` gets arithmetic because the CPU code uses it. The others are plain
containers. Lilac's operators resolve by exact signature, so `@mul` takes a
`Float32`, and you write `v * (0.5 as Float32)` if the literal would
otherwise be read as another type.

## Calling C comfortably

SDL hands back nullable pointers and takes zeroed structures, and these few
helpers keep that noise out of the rest of the code.

```lilac
// file: src/Gpu/gpu.lilac
using Standard
using Standard.C
using Standard.Collections
using Standard.Io
using SDL.C

/// A null `ref T`, for C's optional pointers.
null[T]: function () ref T => @address_to_ptr(0x0) as ref T

/// Whether a `ref` C gave back is null.
is_null[T]: function (value: ref T) Bool => @ptr_to_address(ref value as ref unknown) == 0x0

/// A `T` of all zero bytes: what C's `= {0}` makes.
zeroed[T]: function () value: T {
    storage: @array(T, 1) = @array(T, 1) {}
    value = @array_at(ref storage, 0x0)
}

die: function (what: Format) nothing {
    print_error($"{what} failed: {SDL_GetError()}\n")
    Standard.Process.exit(0x1)
}

/// `count` `T`s' size in bytes, as SDL's sizes want it.
byte_size[T]: function (count: Uint32) Uint32 => (@size_of(T) as Uint).to_uint32_wrapping() * count

/// A zero-terminated copy of `text`, for C. Keep it alive while C reads it.
c_text: function (text: readonly String) bytes: List[CChar] {
    bytes = List[CChar].new()
    view: StringByteView = text.bytes()
    loop if view.next() -> byte: Byte {
        bytes.add(byte.to_int8_wrapping())
    }
    bytes.add(0 as CChar)
}

as_cstring: function (bytes: ref List[CChar]) CString => CString { data = ref bytes.get(0) }
```

`zeroed[T]` deserves a remark. C code writes `T x = {0}` and moves on. Lilac
has no such form for a structure in general, but an `@array` literal is always
zeroed, so an array of one gives the same thing. Any `ref` field in the result
is a null pointer, which is exactly what SDL expects of a field you haven't
filled in. Lilac doesn't check `ref`s for null, so reading one is your
responsibility, as it would be in C.

`byte_size` looks trivial, and it exists because `@size_of` is `@bit_native`
while SDL's sizes are `Uint32`. Every buffer size in the engine goes through
this one function.

## Names as numbers

`Program.set[T]("camera", value)` runs dozens of times per frame, so it must
not allocate or compare strings. Names are hashed instead, with FNV-1a. A
literal's hash is computed at every call, which sounds wasteful and is not:
the names are short, and the whole by-name API costs about 4 µs per frame in
Release.

```lilac
// file: src/Gpu/gpu.lilac
/// FNV-1a of a name. Lookups compare these, so `set` copies nothing and
/// allocates nothing; the library refuses a shader where two names collide.
hash_name: function (name: @byte_buffer) hash: Uint32 {
    hash = 2166136261 as Uint32
    data: ref @bit8 = ref @byte_buffer_ptr(name)
    length: @bit_native = @byte_buffer_len(name)
    at: @bit_native = 0x0
    loop if at != length {
        byte: Uint32 = @load_u8(ref data, at) as Uint8 as Uint32
        hash = hash.to_bits().toggle(byte.to_bits()).to_uint32().wrapping_multiply(16777619 as Uint32)
        at = @i_add_native(at, 0x1)
    }
}

/// `hash_name` of a `String`.
hash_string: function (name: readonly String) hash: Uint32 {
    hash = 2166136261 as Uint32
    view: StringByteView = name.bytes()
    loop if view.next() -> byte: Byte {
        hash = hash.to_bits().toggle((byte as Uint32).to_bits()).to_uint32().wrapping_multiply(16777619 as Uint32)
    }
}
```

Two different names could hash the same, and then `set` would silently write
the wrong value. So the shader library refuses to load a shader where two of
its names collide, which turns a theoretical silent bug into a very unlikely
startup error.

## Buffers and textures

`StorageBuffer[T]` is a handle and a count, and the `T` costs nothing at run
time. All it does is remember what's in the buffer so that binding it to a
shader can check the type, which is the reason this layer exists.

```lilac
// file: src/Gpu/gpu.lilac
StorageBuffer[T]: structure {
    handle: ref SDL_GPUBuffer
    count: Uint32

    create: function (device: ref SDL_GPUDevice, count: Uint32, usage: SDL_GPUBufferUsageFlags) buffer: StorageBuffer[T] {
        info: SDL_GPUBufferCreateInfo { usage = usage, size = byte_size[T](count), props = 0 }
        handle: ref SDL_GPUBuffer = ref SDL_CreateGPUBuffer(ref device, ref info)
        if is_null[SDL_GPUBuffer](ref handle) {
            die("SDL_CreateGPUBuffer")
        }
        buffer = StorageBuffer[T] { handle = ref handle, count = count }
    }

    /// The whole buffer, as a copy pass names it.
    region: function (self: StorageBuffer[T]) SDL_GPUBufferRegion =>
        SDL_GPUBufferRegion { buffer = ref self.handle, offset = 0, size = byte_size[T](self.count) }

    /// `count` elements from `first`.
    region_at: function (self: StorageBuffer[T], first: Uint32, count: Uint32) SDL_GPUBufferRegion =>
        SDL_GPUBufferRegion { buffer = ref self.handle, offset = byte_size[T](first), size = byte_size[T](count) }
}
```

`Texture` remembers its format, shape and size, for the same reason: the
shader library will compare the format against what the shader declared.

```lilac
// file: src/Gpu/gpu.lilac
TextureKind: either(Uint32) {
    Flat
    Layers
    Volume
}

Texture: structure {
    handle: ref SDL_GPUTexture
    format: SDL_GPUTextureFormat
    kind: TextureKind
    width: Uint32
    height: Uint32
    /// The layers of a `.Layers` texture, the depth of a `.Volume` one.
    depth: Uint32

    create: function (device: ref SDL_GPUDevice, format: SDL_GPUTextureFormat, usage: SDL_GPUTextureUsageFlags, width: Uint32, height: Uint32) Texture =>
        make(ref device, .Flat, format, usage, width, height, 1)

    create_layers: function (device: ref SDL_GPUDevice, format: SDL_GPUTextureFormat, usage: SDL_GPUTextureUsageFlags, width: Uint32, height: Uint32, layers: Uint32) Texture =>
        make(ref device, .Layers, format, usage, width, height, layers)

    create_volume: function (device: ref SDL_GPUDevice, format: SDL_GPUTextureFormat, usage: SDL_GPUTextureUsageFlags, width: Uint32, height: Uint32, depth: Uint32) Texture =>
        make(ref device, .Volume, format, usage, width, height, depth)

    private {
        make: function (device: ref SDL_GPUDevice, kind: TextureKind, format: SDL_GPUTextureFormat, usage: SDL_GPUTextureUsageFlags, width: Uint32, height: Uint32, depth: Uint32) texture: Texture {
            info: SDL_GPUTextureCreateInfo = zeroed[SDL_GPUTextureCreateInfo]()
            info.type = SDL_GPU_TEXTURETYPE_2D
            match kind {
                .Layers => info.type = SDL_GPU_TEXTURETYPE_2D_ARRAY
                .Volume => info.type = SDL_GPU_TEXTURETYPE_3D
                .Flat => {}
            }
            info.format = format
            info.usage = usage
            info.width = width
            info.height = height
            info.layer_count_or_depth = depth
            info.num_levels = 1
            info.sample_count = SDL_GPU_SAMPLECOUNT_1
            handle: ref SDL_GPUTexture = ref SDL_CreateGPUTexture(ref device, ref info)
            if is_null[SDL_GPUTexture](ref handle) {
                die("SDL_CreateGPUTexture")
            }
            texture = Texture { handle = ref handle, format = format, kind = kind, width = width, height = height, depth = depth }
        }
    }

    /// The whole texture, as a copy pass names it.
    region: function (self: Texture) SDL_GPUTextureRegion =>
        SDL_GPUTextureRegion { texture = ref self.handle, mip_level = 0, layer = 0, x = 0, y = 0, z = 0, w = self.width, h = self.height, d = 1 }

    /// One layer of a `.Layers` texture.
    layer_region: function (self: Texture, layer: Uint32) SDL_GPUTextureRegion =>
        SDL_GPUTextureRegion { texture = ref self.handle, mip_level = 0, layer = layer, x = 0, y = 0, z = 0, w = self.width, h = self.height, d = 1 }
}
```

Nothing here releases itself. GPU resources are owned in bulk rather than
individually, by `Tools` in chapter 8 and `SceneBuffers` after it. A
per-object `@on_drop` would need each handle to know its device, and the
engine has a few dozen textures that all live exactly as long as the
renderer.

## Getting bytes to the GPU

The GPU can't read your memory directly. You write into a *transfer buffer*,
then a copy pass moves it to its destination. `Uploader` wraps one transfer
buffer that's refilled per frame.

```lilac
// file: src/Gpu/gpu.lilac
/// Bytes on their way to the GPU: one transfer buffer, refilled each frame.
Uploader: structure {
    device: ref SDL_GPUDevice
    transfer: ref SDL_GPUTransferBuffer
    capacity: Uint32
    used: Uint32
    mapped: ref unknown

    create: function (device: ref SDL_GPUDevice, capacity: Uint32) uploader: Uploader {
        info: SDL_GPUTransferBufferCreateInfo { usage = SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD, size = capacity, props = 0 }
        transfer: ref SDL_GPUTransferBuffer = ref SDL_CreateGPUTransferBuffer(ref device, ref info)
        if is_null[SDL_GPUTransferBuffer](ref transfer) {
            die("SDL_CreateGPUTransferBuffer")
        }
        uploader = Uploader { device = ref device, transfer = ref transfer, capacity = capacity, used = 0, mapped = @address_to_ptr(0x0) }
    }

    release: function (self) nothing {
        SDL_ReleaseGPUTransferBuffer(ref self.device, ref self.transfer)
    }

    /// Starts a frame's uploads. Cycling hands back fresh memory when the
    /// GPU still reads the last frame's.
    begin: function (self) nothing {
        self.mapped = SDL_MapGPUTransferBuffer(ref self.device, ref self.transfer, true)
        self.used = 0
    }

    /// Room for `bytes` more, and where it is.
    reserve: function (self, bytes: Uint32) offset: Uint32 {
        offset = self.used
        if self.used + bytes > self.capacity {
            @panic("upload budget exceeded")
        }
        self.used += bytes
    }

    /// The address of `offset`, between `begin` and `end`.
    at: function (self: readonly Uploader, offset: Uint32) ref unknown => @ptr_add(self.mapped, (offset as Uint) as @bit_native)

    /// Copies `count` `T`s from `items` in and says where they went.
    add[T]: function (self, items: ref T, count: Uint32) offset: Uint32 {
        size: Uint32 = byte_size[T](count)
        offset = self.reserve(size)
        @memcpy(self.at(offset), ref items as ref unknown, (size as Uint) as @bit_native)
    }

    /// Ends the writes; the copy pass may now read them.
    end: function (self) nothing {
        SDL_UnmapGPUTransferBuffer(ref self.device, ref self.transfer)
    }

    /// Queues the items written at `offset` for the whole of `target`.
    to_buffer[T]: function (self, copy: ref SDL_GPUCopyPass, offset: Uint32, target: StorageBuffer[T]) nothing {
        source: SDL_GPUTransferBufferLocation { transfer_buffer = ref self.transfer, offset = offset }
        destination: SDL_GPUBufferRegion = target.region()
        SDL_UploadToGPUBuffer(ref copy, ref source, ref destination, false)
    }

    /// Queues `count` items written at `offset` for `target`, from element `first`.
    to_buffer_at[T]: function (self, copy: ref SDL_GPUCopyPass, offset: Uint32, target: StorageBuffer[T], first: Uint32, count: Uint32) nothing {
        source: SDL_GPUTransferBufferLocation { transfer_buffer = ref self.transfer, offset = offset }
        destination: SDL_GPUBufferRegion = target.region_at(first, count)
        SDL_UploadToGPUBuffer(ref copy, ref source, ref destination, false)
    }

    /// Queues pixels written at `offset` for `target`, tightly packed.
    to_texture: function (self, copy: ref SDL_GPUCopyPass, offset: Uint32, target: Texture) nothing {
        source: SDL_GPUTextureTransferInfo { transfer_buffer = ref self.transfer, offset = offset, pixels_per_row = 0, rows_per_layer = 0 }
        destination: SDL_GPUTextureRegion = target.region()
        SDL_UploadToGPUTexture(ref copy, ref source, ref destination, false)
    }
}
```

`begin` passes `cycle = true` to the map call. That is SDL's answer to "the
GPU may still be reading last frame's upload". If the buffer is in flight,
SDL quietly hands you a different piece of memory, and you never need a ring
buffer of your own. The same trick with `cycle` applies to any resource you
rewrite every frame.

`to_buffer` passes `false` for its own cycle argument. The GPU carries out a
command buffer's work in order, so overwriting the destination in place is safe,
and everything recorded after the copy sees the new data.

`add[T]` takes a `ref T` to the first element and a count, which is what you
have from a `List` via `get_unsafe_slice().base()`. The type parameter means
the byte size can't be wrong.

## Getting bytes back

Tests and screenshots need the reverse trip. The data is only valid after
the submission's fence signals.

```lilac
// file: src/Gpu/gpu.lilac
/// `count` `T`s on their way back from the GPU.
Readback[T]: structure {
    device: ref SDL_GPUDevice
    transfer: ref SDL_GPUTransferBuffer
    count: Uint32

    create: function (device: ref SDL_GPUDevice, count: Uint32) result: Readback[T] {
        info: SDL_GPUTransferBufferCreateInfo { usage = SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD, size = byte_size[T](count), props = 0 }
        transfer: ref SDL_GPUTransferBuffer = ref SDL_CreateGPUTransferBuffer(ref device, ref info)
        if is_null[SDL_GPUTransferBuffer](ref transfer) {
            die("SDL_CreateGPUTransferBuffer")
        }
        result = Readback[T] { device = ref device, transfer = ref transfer, count = count }
    }

    /// Queues a copy of `source`, which must hold the same `T`.
    from_buffer: function (self, copy: ref SDL_GPUCopyPass, source: StorageBuffer[T]) nothing {
        region: SDL_GPUBufferRegion = source.region()
        target: SDL_GPUTransferBufferLocation { transfer_buffer = ref self.transfer, offset = 0 }
        SDL_DownloadFromGPUBuffer(ref copy, ref region, ref target)
    }

    /// Queues a copy of `source`'s texels. `T` must be its texel type.
    from_texture: function (self, copy: ref SDL_GPUCopyPass, source: Texture) nothing {
        region: SDL_GPUTextureRegion = source.region()
        target: SDL_GPUTextureTransferInfo { transfer_buffer = ref self.transfer, offset = 0, pixels_per_row = 0, rows_per_layer = 0 }
        SDL_DownloadFromGPUTexture(ref copy, ref region, ref target)
    }

    /// The items, once the fence of the copy's submission has signalled.
    map: function (self) items: ref T {
        items = SDL_MapGPUTransferBuffer(ref self.device, ref self.transfer, false) as ref T
    }

    unmap: function (self) nothing {
        SDL_UnmapGPUTransferBuffer(ref self.device, ref self.transfer)
    }
}
```

```lilac
// file: src/Gpu/gpu.lilac
/// Waits for `fence`, then gives it back.
wait_for: function (device: ref SDL_GPUDevice, fence: ref SDL_GPUFence) nothing {
    fences: @array(CPointer[SDL_GPUFence], 1) = @array(CPointer[SDL_GPUFence], 1) {}
    @array_at(ref fences, 0x0) = CPointer[SDL_GPUFence] { address = ref fence }
    if not SDL_WaitForGPUFences(ref device, true, ref @array_at(ref fences, 0x0), 1) {
        die("SDL_WaitForGPUFences")
    }
    SDL_ReleaseGPUFence(ref device, ref fence)
}

/// Writes `pixels` (RGBA8, tightly packed) as a BMP.
save_bmp: function (pixels: ref unknown, width: Int, height: Int, path: CString) nothing {
    surface: ref SDL_Surface = ref SDL_CreateSurfaceFrom(width.to_int32_wrapping(), height.to_int32_wrapping(), SDL_PIXELFORMAT_RGBA32, pixels, (width * 4).to_int32_wrapping())
    SDL_SaveBMP(ref surface, path)
    SDL_DestroySurface(ref surface)
}
```

`wait_for` is for startup work and tests. A running game should never wait
on the GPU mid-frame. The `CPointer` array is how Lilac spells C's array of
pointers: `SDL_WaitForGPUFences` takes `SDL_GPUFence *const *`, and `@array`
elements can't be bare `ref`s.

## Where this leaves you

The project now has a typed foundation, but it can't run a shader. The next
two chapters fix that, and they are the part of this engine that pays for
itself on the first day. Every bug that a typed buffer and a reflected layout
prevents would have been a black screen with no error message.
