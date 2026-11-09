# 8. The frame as a list of objects

This chapter is the backbone of the renderer. It's short on graphics and long on
structure, and everything that follows hangs from it.

The goal is an engine you can take apart. A game should be able to drop the
clouds, replace the water, or put its own effect between two passes, without
changing the engine or even recompiling it conceptually. So:

- **Each pass is one object in one file**, with its own settings, shaders and
  textures. Nothing else knows what's inside.
- **The renderer is an ordered list of passes.** It knows nothing about clouds or
  water, only "run these in order".
- **Passes communicate through a board**, a little table of named textures. A
  pass reads what earlier passes published and publishes what it made. It never
  names another pass.

Lilac has no inheritance, and doesn't need it. It has what
`Standard.Heap.Allocator` and `Standard.Io.Writer` use: **an interface is an
object's address plus function references**. A type is a pass by having a `run`
function, and that's the entire contract.

## Numbers that define the picture

```lilac
// file: src/Render/settings.lilac
using Standard
using Gpu

/// What the player sees, in final pixels.
VIEW_W: Int => 384
VIEW_H: Int => 216
/// One extra pixel each side, so the picture can shift by a fraction of one.
MARGIN: Int => 1
/// The picture's size. Everything else follows from these.
FINAL_W: Int => VIEW_W + MARGIN * 2
FINAL_H: Int => VIEW_H + MARGIN * 2

/// The light domain: what the cascades know about, in world pixels.
DOMAIN_W: Int => 512
DOMAIN_H: Int => 320
CASCADES: Int => 5
/// Pixels between cascade 0's probes.
SPACING0: Int => 2
/// The domain moves in steps of the top cascade's spacing, so probes never swim.
DOMAIN_SNAP: Float32 => 32.0

half_view: function () Vec2 => Vec2.of(to_f32(FINAL_W) * 0.5, to_f32(FINAL_H) * 0.5)
probes0: function () Vec2 => Vec2.of(to_f32(DOMAIN_W / SPACING0), to_f32(DOMAIN_H / SPACING0))
domain_size: function () Vec2 => Vec2.of(to_f32(DOMAIN_W), to_f32(DOMAIN_H))

/// `2^n`.
pow2: function (n: Int) value: Int {
    value = 1
    i: Int = 0
    loop if i < n {
        value *= 2
        i += 1
    }
}
```

Everything else follows from these. The `MARGIN` is one extra pixel per side, the
price of smooth scrolling, as chapter 15 explains. The light domain is bigger than
the view, so that a light just off-screen still lights the screen.

## Tools

Every pass needs the device, the shader library and a few samplers. Rather than
pass each separately, there's one small value that holds them, and it also owns
textures. Almost every texture in the engine lives exactly as long as the renderer
does, so `Tools.release` frees them all at once. Passes never think about it.

```lilac
// file: src/Render/tools.lilac
using Standard
using Standard.Collections
using Standard.Heap
using SDL.C
using Gpu
using Shaders

/// What every pass is built with: the device, the shader library, the
/// samplers, and the textures made here, which live and die together.
Tools: structure {
    device: ref SDL_GPUDevice
    library: ref ShaderLibrary
    nearest: ref SDL_GPUSampler
    linear: ref SDL_GPUSampler
    /// Linear, and wrapping: for noise that tiles.
    repeat: ref SDL_GPUSampler
    /// G-buffer pixels per final pixel, per axis. 2 anti-aliases; 1 keeps
    /// every edge on the pixel grid, the way hand-placed pixels are.
    scale: Int

    private {
        kept: ref List[Texture]
    }

    create: function (device: ref SDL_GPUDevice, library: ref ShaderLibrary, scale: Int) tools: Tools {
        tools = Tools {
            scale = scale
            device = ref device
            library = ref library
            nearest = ref make_sampler(ref device, SDL_GPU_FILTER_NEAREST, SDL_GPU_SAMPLERADDRESSMODE_CLAMP_TO_EDGE)
            linear = ref make_sampler(ref device, SDL_GPU_FILTER_LINEAR, SDL_GPU_SAMPLERADDRESSMODE_CLAMP_TO_EDGE)
            repeat = ref make_sampler(ref device, SDL_GPU_FILTER_LINEAR, SDL_GPU_SAMPLERADDRESSMODE_REPEAT)
            kept = ref get_default_allocator().create[List[Texture]](List[Texture].new())
        }
    }

    /// Hands `texture` to these tools: `release` releases it.
    keep: function (self: Tools, texture: Texture) same: Texture {
        self.kept.add(texture)
        same = texture
    }

    /// A texture the compute shaders fill and everything else samples.
    target: function (self: Tools, format: SDL_GPUTextureFormat, width: Int, height: Int) Texture =>
        self.keep(Texture.create(ref self.device, format, SDL_GPU_TEXTUREUSAGE_SAMPLER.union(SDL_GPU_TEXTUREUSAGE_COMPUTE_STORAGE_WRITE), to_u32(width), to_u32(height)))

    /// A texture a render pass fills and compute shaders then sample.
    drawn: function (self: Tools, format: SDL_GPUTextureFormat, width: Int, height: Int) Texture =>
        self.keep(Texture.create(ref self.device, format, SDL_GPU_TEXTUREUSAGE_SAMPLER.union(SDL_GPU_TEXTUREUSAGE_COLOR_TARGET), to_u32(width), to_u32(height)))

    /// Submits work recorded once at start-up, and waits for it.
    finish: function (self: Tools, cmd: ref SDL_GPUCommandBuffer) nothing {
        wait_for(ref self.device, ref SDL_SubmitGPUCommandBufferAndAcquireFence(ref cmd))
    }

    /// Releases every texture kept here, and the samplers.
    release: function (self: Tools) nothing {
        i: Int = 0
        loop if i < self.kept.get_count() {
            SDL_ReleaseGPUTexture(ref self.device, ref self.kept.get(i).handle)
            i += 1
        }
        get_default_allocator().destroy[List[Texture]](ref self.kept)
        SDL_ReleaseGPUSampler(ref self.device, ref self.nearest)
        SDL_ReleaseGPUSampler(ref self.device, ref self.linear)
        SDL_ReleaseGPUSampler(ref self.device, ref self.repeat)
    }
}
```

```lilac
// file: src/Render/tools.lilac
make_sampler: function (device: ref SDL_GPUDevice, filter: SDL_GPUFilter, address: SDL_GPUSamplerAddressMode) sampler: ref SDL_GPUSampler {
    info: SDL_GPUSamplerCreateInfo = zeroed[SDL_GPUSamplerCreateInfo]()
    info.min_filter = filter
    info.mag_filter = filter
    info.address_mode_u = address
    info.address_mode_v = address
    info.address_mode_w = address
    sampler = ref SDL_CreateGPUSampler(ref device, ref info)
    if is_null[SDL_GPUSampler](ref sampler) {
        die("SDL_CreateGPUSampler")
    }
}

/// A colour target cleared at the start of its pass and kept at the end.
clearing: function (texture: Texture) info: SDL_GPUColorTargetInfo {
    info = zeroed[SDL_GPUColorTargetInfo]()
    info.texture = ref texture.handle
    info.load_op = SDL_GPU_LOADOP_CLEAR
    info.store_op = SDL_GPU_STOREOP_STORE
}
```

`kept` is a `ref List[Texture]`, allocated on the heap, because `Tools` is passed
around by value and all copies need to share one list. Copying `Tools` copies a
pointer.

## What a frame looks at

Four plain values describe a frame. Think of these as the arguments to a pure
function from the world to the picture.

`View` is the camera. Chapter 13 will explain `distance`.

```lilac
// file: src/Render/view.lilac
using Standard
using Gpu

/// The camera, set per frame.
View: structure {
    camera: Vec2
    /// D: how far the camera is in front of z = 0.
    distance: Float32
    z_near: Float32
    z_far: Float32
    time: Float32

    /// The usual lens, looking at `camera`.
    at: function (camera: Vec2, time: Float32) View => View {
        camera = camera
        distance = 600.0
        z_near = -200.0
        z_far = 3000.0
        time = time
    }

    /// The world position of the light domain's corner: snapped, so the
    /// probes stay put in the world while the camera moves.
    domain_origin: function (self: View) Vec2 => Vec2.of(
        ((self.camera.x - to_f32(DOMAIN_W) * 0.5) / DOMAIN_SNAP).floor() * DOMAIN_SNAP,
        ((self.camera.y - to_f32(DOMAIN_H) * 0.5) / DOMAIN_SNAP).floor() * DOMAIN_SNAP
    )
}
```

`domain_origin` is the crucial detail in that file. It snaps to multiples of 32 so
that the light probes stay put in the world as the camera moves. If they moved with
the camera, the light would crawl.

`Style` is how far the picture leans from a photograph towards a painting (chapter
16), in one object that's read by every pass that has an opinion:

```lilac
// file: src/Render/view.lilac
/// How far the picture leans from a photograph towards a painting. One
/// object, read by every pass that has an opinion.
Style: structure {
    /// Light on surfaces comes in steps, this many per doubling; 0 is smooth.
    bands_per_stop: Float32
    saturation: Float32
    exposure: Float32
    bloom: Float32
    /// The same steps of light, for clouds. 0 is smooth.
    cloud_bands: Float32
    /// How many steps a cloud's opacity comes in. 0 is smooth.
    cloud_layers: Float32
    /// What a cloud's colour is multiplied by where it is dark...
    cloud_shadow: Vec4
    /// ...and where it is bright.
    cloud_light: Vec4

    /// As close to a photograph as the engine goes.
    REALISTIC: Style => Style {
        bands_per_stop = 0.0
        saturation = 1.0
        exposure = 0.9
        bloom = 0.05
        cloud_bands = 0.0
        cloud_layers = 0.0
        cloud_shadow = Vec4.of(1.0, 1.0, 1.0, 1.0)
        cloud_light = Vec4.of(1.0, 1.0, 1.0, 1.0)
    }

    /// Hand-painted: stepped light, hue-shifted shadows, punchy colour.
    PAINTED: Style => Style {
        bands_per_stop = 1.6
        saturation = 1.35
        exposure = 1.0
        bloom = 0.02
        cloud_bands = 2.5
        cloud_layers = 3.0
        cloud_shadow = Vec4.of(0.62, 0.68, 1.0, 1.0)
        cloud_light = Vec4.of(1.08, 1.02, 0.92, 1.0)
    }
}
```

`Lighting` is the outdoors:

```lilac
// file: src/Render/view.lilac
/// The light outdoors, set per frame.
Lighting: structure {
    style: Style
    /// Towards the sun, unit length; z points at the camera.
    sun_direction: Vec4
    sun_color: Vec4
    /// What cascade rays that reach the top see.
    sky: Vec4
    /// What is left where the cascades know nothing.
    ambient: Vec4
    zenith: Vec4
    horizon: Vec4
    /// How far light gets into solid things before it falls to 1/e, per channel.
    edge_depth: Vec4

    /// A clear afternoon.
    daytime: function (style: Style) Lighting => Lighting {
        style = style
        sun_direction = Vec4.of(0.42, -0.72, 0.55, 0.0)
        sun_color = Vec4.of(2.2, 1.95, 1.5, 0.0)
        sky = Vec4.of(0.55, 0.72, 1.0, 1.0)
        ambient = Vec4.of(0.05, 0.06, 0.08, 0.0)
        zenith = Vec4.of(0.20, 0.38, 0.70, 1.0)
        horizon = Vec4.of(0.75, 0.80, 0.85, 1.0)
        edge_depth = Vec4.of(6.0, 4.0, 3.0, 0.0)
    }
}
```

And `WaterBody`, one slab of water, covered in chapter 14:

```lilac
// file: src/Render/view.lilac
/// One body of water: a slab parallel to the screen.
WaterBody: structure {
    left: Float32
    right: Float32
    level: Float32
    z_near: Float32
    z_far: Float32
    /// Per world pixel, per channel.
    extinction: Vec4
    scatter: Vec4
    /// The thin line where the top of the water meets its cut-away front:
    /// rgb multiplies the light there, a is its thickness in final pixels.
    /// 0 thickness draws none.
    line: Vec4
}
```

## The scene on the GPU

`SceneBuffers` is everything a frame draws, in the GPU's memory, and it's the only
place that has to know how a `ShapeBook` becomes buffers. Note that the first
`occluder_count` instances are the ones that block light, a convention the light
pass relies on so it can draw only those.

```lilac
// file: src/Render/scene_buffers.lilac
using Standard
using Standard.Collections
using SDL.C
using Gpu
using Shaders
using Curves

/// Everything a frame draws, in the GPU's memory.
SceneBuffers: structure {
    instances: StorageBuffer[InstanceData]
    instance_count: Uint32
    /// The first `occluder_count` instances are what light sees.
    occluder_count: Uint32
    shapes: StorageBuffer[ShapeData]
    bands: StorageBuffer[BandData]
    refs: StorageBuffer[Uint32]
    curves: StorageBuffer[CurveData]
    materials: StorageBuffer[MaterialData]
    normals: Texture
    skin: StorageBuffer[SkinVertex]
    bones: StorageBuffer[BonePose]
    characters: List[SkinnedDraw]

    /// Sends a cooked book to the GPU and bakes its normals.
    create: function (tools: Tools, book: readonly ShapeBook, instances: readonly List[InstanceData], occluder_count: Int, materials: readonly List[MaterialData], skin: readonly List[SkinVertex], bone_count: Int, characters: List[SkinnedDraw]) scene: SceneBuffers {
        drawing: SDL_GPUBufferUsageFlags = SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ
        uploader: Uploader = Uploader.create(ref tools.device, 16777216)
        uploader.begin()
        setup: ref SDL_GPUCommandBuffer = ref SDL_AcquireGPUCommandBuffer(ref tools.device)
        copy: ref SDL_GPUCopyPass = ref SDL_BeginGPUCopyPass(ref setup)
        scene = SceneBuffers {
            instances = upload[InstanceData](tools, ref copy, ref uploader, instances, drawing)
            instance_count = to_u32(instances.get_count())
            occluder_count = to_u32(occluder_count)
            shapes = upload[ShapeData](tools, ref copy, ref uploader, book.shapes, drawing)
            bands = upload[BandData](tools, ref copy, ref uploader, book.bands, drawing)
            refs = upload[Uint32](tools, ref copy, ref uploader, book.refs, drawing)
            curves = upload[CurveData](tools, ref copy, ref uploader, book.curves, drawing.union(SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ))
            materials = upload[MaterialData](tools, ref copy, ref uploader, materials, drawing)
            normals = tools.target(SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM, book.atlas_w, book.atlas_h)
            skin = upload[SkinVertex](tools, ref copy, ref uploader, skin, drawing)
            bones = StorageBuffer[BonePose].create(ref tools.device, to_u32(bone_count), drawing)
            characters = characters
        }
        uploader.end()
        SDL_EndGPUCopyPass(ref copy)
        bake_normals(tools, ref setup, book, scene)
        tools.finish(ref setup)
        uploader.release()
    }

    /// Binds what every program that draws curves reads.
    bind_shapes: function (self: SceneBuffers, program: ref Program) nothing {
        program.storage[ShapeData]("shapes", self.shapes)
        program.storage[BandData]("bands", self.bands)
        program.storage[Uint32]("refs", self.refs)
        program.storage[CurveData]("curves", self.curves)
        program.storage[MaterialData]("materials", self.materials)
    }

    /// Gives the buffers back. `normals` went to `Tools`.
    release: function (self, device: ref SDL_GPUDevice) nothing {
        SDL_ReleaseGPUBuffer(ref device, ref self.instances.handle)
        SDL_ReleaseGPUBuffer(ref device, ref self.shapes.handle)
        SDL_ReleaseGPUBuffer(ref device, ref self.bands.handle)
        SDL_ReleaseGPUBuffer(ref device, ref self.refs.handle)
        SDL_ReleaseGPUBuffer(ref device, ref self.curves.handle)
        SDL_ReleaseGPUBuffer(ref device, ref self.materials.handle)
        SDL_ReleaseGPUBuffer(ref device, ref self.skin.handle)
        SDL_ReleaseGPUBuffer(ref device, ref self.bones.handle)
    }
}
```

```lilac
// file: src/Render/scene_buffers.lilac
/// Uploads `items` to a new buffer.
upload[T]: function (tools: Tools, copy: ref SDL_GPUCopyPass, uploader: ref Uploader, items: readonly List[T], usage: SDL_GPUBufferUsageFlags) buffer: StorageBuffer[T] {
    buffer = StorageBuffer[T].create(ref tools.device, to_u32(items.get_count()), usage)
    slice: UnsafeSlice[T] = items.get_unsafe_slice()
    offset: Uint32 = uploader.add[T](ref slice.base(), to_u32(items.get_count()))
    uploader.to_buffer[T](ref copy, offset, buffer)
}
```

And this is where the normal bake from chapter 6 is launched: one dispatch per
shape, each writing its own rectangle.

```lilac
// file: src/Render/scene_buffers.lilac
/// One dispatch per shape: each writes its own rectangle of the atlas.
bake_normals: function (tools: Tools, cmd: ref SDL_GPUCommandBuffer, book: readonly ShapeBook, scene: SceneBuffers) nothing {
    bake: ref Program = ref tools.library.compute("BakeNormals.comp")
    bake.storage[CurveData]("curves", scene.curves)
    bake.image("output", scene.normals)
    i: Int = 0
    loop if i < book.jobs.get_count() {
        job: readonly BakeJob = ref book.jobs.read(i)
        bake.set[Int2]("atlas_min", Int2.of(job.atlas_x, job.atlas_y))
        bake.set[Vec2]("local_min", job.local_min)
        bake.set[Vec2]("local_per_texel", Vec2.of(job.local_per_texel, job.local_per_texel))
        bake.set[Uint32]("first_curve", job.first_curve)
        bake.set[Uint32]("curve_count", job.curve_count)
        bake.set[Int32]("profile", @tag(job.style.profile))
        bake.set[Float32]("radius", job.style.radius)
        bake.set[Float32]("strength", job.style.strength)
        bake.set[Float32]("noise_scale", job.style.noise_scale)
        bake.set[Float32]("noise_strength", job.style.noise_strength)
        bake.dispatch(ref cmd, to_u32(job.width), to_u32(job.height))
        i += 1
    }
}
```

`Program` values persist, so the loop only sets what differs per shape, and
`bake` is simply looked up by name once. Notice how little ceremony the by-name
API needs: this is the whole CPU side of chapter 6.

## The interface

```lilac
// file: src/Render/pass.lilac
using Standard
using Standard.Collections
using Standard.Heap
using SDL.C
using Gpu
using Shaders
using Standard.Testing

/// One step of the frame, whatever its type: the object's address and its
/// `run`, as `Standard.Heap.Allocator` is an allocator's address and its
/// functions. A type is a pass by having
///
///     run: function (self, frame: ref Frame) nothing
Pass: structure {
    name: @byte_buffer
    enabled: Bool

    private {
        target: ref unknown
        runner: ref function (target: ref unknown, frame: ref Frame) nothing
        destroyer: ref function (target: ref unknown) nothing
    }

    of[T]: function (name: @byte_buffer, target: ref T) pass: Pass {
        pass = Pass {
            name = name
            enabled = true
            target = ref target as ref unknown
            runner = ref T.run as ref unknown as ref function (target: ref unknown, frame: ref Frame) nothing
            destroyer = ref destroy_object[T] as ref unknown as ref function (target: ref unknown) nothing
        }
    }

    run: function (self, frame: ref Frame) nothing {
        self.runner(self.target, ref frame)
    }

    destroy: function (self) nothing {
        self.destroyer(self.target)
    }
}

destroy_object[T]: function (target: ref T) nothing {
    get_default_allocator().destroy[T](ref target)
}
```

There's some apparent trickery in `of[T]`, so let's go through it. `ref T.run`
is the address of `T`'s `run` method, whose first parameter is `self`, a `ref T`.
The `Pass` stores it with that first parameter erased to `ref unknown`. A `ref`
is a pointer whichever way it's typed, so calling through the erased version is
exactly calling the original. Two casts through `ref unknown` are how Lilac
insists you say "I know what I'm doing".

If `T` has no suitable `run`, the instance `Pass.of[T]` doesn't compile, and you get
an error at your `add[T]` call. So in spite of the erasure, this is statically
checked: **a type is a pass by having `run: function (self, frame: ref Frame) nothing`**.

`destroyer` is the same trick with `destroy_object[T]`, a generic function whose
instance knows how to free a `T` from the heap and run its `@on_drop`.

## The board

```lilac
// file: src/Render/pass.lilac
BoardEntry: structure {
    name: @byte_buffer
    hash: Uint32
    texture: Texture
}

/// What the frame's passes hand each other, by name. A pass reads what
/// earlier passes published and publishes what it made, and never names
/// another pass, so any of them can be left out, replaced or added to.
Board: structure {
    /// The pass now running, for the error when it asks for too much.
    running: @byte_buffer

    private {
        entries: List[BoardEntry]
    }

    new: function () Board => Board { running = "", entries = List[BoardEntry].new() }

    clear: function (self) nothing {
        self.entries.remove_range(Range.of(0, self.entries.get_count()))
    }

    /// `texture` is now what `name` means, for the rest of the frame.
    publish: function (self, name: @byte_buffer, texture: Texture) nothing {
        hash: Uint32 = hash_name(name)
        i: Int = 0
        loop if i < self.entries.get_count() {
            if self.entries.read(i).hash == hash {
                self.entries.get(i).texture = texture
                return
            }
            i += 1
        }
        self.entries.add(BoardEntry { name = name, hash = hash, texture = texture })
    }

    /// What `name` means now. Asking for what nothing has published is a
    /// mistake in how the passes are put together, and stops the program.
    texture: function (self: readonly Board, name: @byte_buffer) found: Texture {
        hash: Uint32 = hash_name(name)
        i: Int = 0
        loop if i < self.entries.get_count() {
            if self.entries.read(i).hash == hash {
                found = self.entries.read(i).texture
                return
            }
            i += 1
        }
        known: String = String.new("")
        i = 0
        loop if i < self.entries.get_count() {
            known.add($" {self.entries.read(i).name}")
            i += 1
        }
        @panic($"the `{self.running}` pass needs `{name}`, which no earlier pass has published. So far:{known}")
    }
}
```

A disabled pass doesn't publish anything, and the pass after it reads whatever
was last published under that name. That's the entire mechanism for optional
passes. `"color"` is simply "the picture so far": shade publishes it, fog replaces
it with a foggy version, water replaces that with a watery one. Take fog away and
water reads shade's output, with no change to either.

If a pass needs something nobody published, it stops, and says exactly who needs
what:

```text
the `shade` pass needs `sun`, which no earlier pass has published. So far: albedo normal light surface
```

## The frame

Passes receive one `Frame`, which holds everything they may look at. It also has
three helpers for what many passes have in common.

```lilac
// file: src/Render/pass.lilac
/// All a pass gets to see. It knows the camera, the light, the water and the
/// scene, and through the board what the passes before it made.
Frame: structure {
    cmd: ref SDL_GPUCommandBuffer
    tools: Tools
    view: View
    lighting: Lighting
    water: WaterBody
    scene: ref SceneBuffers
    board: ref Board

    /// Binds the board's `name` to the program's parameter of that name.
    read: function (self, program: ref Program, name: @byte_buffer) nothing {
        program.texture(name, self.board.texture(name), ref self.tools.nearest)
    }

    /// The same, filtered.
    read_linear: function (self, program: ref Program, name: @byte_buffer) nothing {
        program.texture(name, self.board.texture(name), ref self.tools.linear)
    }

    /// Sets the camera, which every picture-space program declares.
    bind_camera: function (self, program: ref Program) nothing {
        program.set[Vec2]("camera", self.view.camera)
        program.set[Vec2]("half_view", half_view())
        program.set[Float32]("distance", self.view.distance)
    }

    /// Sets what `rc_common.slang` reads: where the light field is.
    bind_light_field: function (self, program: ref Program) nothing {
        program.set[Vec2]("domain_origin", self.view.domain_origin())
        program.set[Vec2]("domain_size", domain_size())
        program.set[Vec2]("probes", probes0())
        program.set[Float32]("spacing", to_f32(SPACING0))
        self.read_linear(ref program, "cascade0")
    }

    /// Sets the water's extent, for programs that treat it as a place.
    bind_water_extent: function (self, program: ref Program) nothing {
        program.set[Float32]("water_left", self.water.left)
        program.set[Float32]("water_right", self.water.right)
        program.set[Float32]("water_level", self.water.level)
        program.set[Float32]("water_z_near", self.water.z_near)
        program.set[Float32]("water_z_far", self.water.z_far)
    }
}
```

And a test of the board's rules. These tests don't touch the GPU, so they run
anywhere `lilac test` does:

```lilac
// file: src/Render/pass.lilac
test "the board hands back what was published last" {
    board: Board = Board.new()
    first: Texture = zeroed[Texture]()
    first.width = 1
    second: Texture = zeroed[Texture]()
    second.width = 2
    board.publish("color", first)
    board.publish("other", second)
    board.publish("color", second)
    expect_equal[Uint32](board.texture("color").width, 2)
    expect_equal[Uint32](board.texture("other").width, 2)
    board.clear()
    board.publish("color", first)
    expect_equal[Uint32](board.texture("color").width, 1)
}
```

## The renderer

Now the part that holds the list. It's about a hundred lines, with no
knowledge of what any pass does.

```lilac
// file: src/Render/renderer.lilac
using Standard
using Standard.Collections
using Standard.Heap
using SDL.C
using Gpu

/// The frame: an ordered list of passes, which it owns, and the board they
/// share.
Renderer: structure {
    private {
        passes: List[Pass]
        board: Board
    }

    new: function () Renderer => Renderer { passes = List[Pass].new(), board = Board.new() }

    /// Runs `pass` after those already added. It moves to the heap once, so
    /// it stays put; the answer is where, for changing its settings later.
    add[T]: function (self, name: @byte_buffer, pass: T) added: ref T {
        added = ref get_default_allocator().create[T](pass)
        self.passes.add(Pass.of[T](name, ref added))
    }

    /// Runs `pass` just before the pass called `other`.
    add_before[T]: function (self, other: @byte_buffer, name: @byte_buffer, pass: T) added: ref T {
        at: Int = self.index_of(other)
        added = ref get_default_allocator().create[T](pass)
        self.passes.insert(at, Pass.of[T](name, ref added))
    }

    /// A disabled pass is skipped: what it would publish, the pass after it
    /// finds as the pass before it left it.
    set_enabled: function (self, name: @byte_buffer, enabled: Bool) nothing {
        self.passes.get(self.index_of(name)).enabled = enabled
    }

    /// Records the whole frame.
    render: function (self, cmd: ref SDL_GPUCommandBuffer, tools: Tools, view: View, lighting: Lighting, water: WaterBody, scene: ref SceneBuffers) nothing {
        frame: Frame {
            cmd = ref cmd
            tools = tools
            view = view
            lighting = lighting
            water = water
            scene = ref scene
            board = ref self.board
        }
        self.board.clear()
        i: Int = 0
        loop if i < self.passes.get_count() {
            if self.passes.read(i).enabled {
                self.run_pass(i, ref frame)
            }
            i += 1
        }
    }

    /// Records one pass alone, reading what the last whole frame published:
    /// how `Profiler` times them.
    render_only: function (self, which: Int, cmd: ref SDL_GPUCommandBuffer, tools: Tools, view: View, lighting: Lighting, water: WaterBody, scene: ref SceneBuffers) nothing {
        frame: Frame {
            cmd = ref cmd
            tools = tools
            view = view
            lighting = lighting
            water = water
            scene = ref scene
            board = ref self.board
        }
        self.run_pass(which, ref frame)
    }

    pass_count: function (self: readonly Renderer) Int => self.passes.get_count()

    pass_name: function (self: readonly Renderer, which: Int) @byte_buffer => self.passes.read(which).name

    is_enabled: function (self: readonly Renderer, which: Int) Bool => self.passes.read(which).enabled

    /// What the last frame published as `name`: for debug views and readbacks.
    published: function (self: readonly Renderer, name: @byte_buffer) Texture => self.board.texture(name)

    /// The finished picture of the last frame.
    picture: function (self: readonly Renderer) Texture => self.published("final")

    @on_drop: function (self) nothing {
        i: Int = 0
        loop if i < self.passes.get_count() {
            self.passes.get(i).destroy()
            i += 1
        }
    }

    private {
        run_pass: function (self, which: Int, frame: ref Frame) nothing {
            self.board.running = self.passes.read(which).name
            self.passes.get(which).run(ref frame)
        }

        index_of: function (self: readonly Renderer, name: @byte_buffer) index: Int {
            index = 0
            hash: Uint32 = hash_name(name)
            loop if index < self.passes.get_count() {
                if hash_name(self.passes.read(index).name) == hash {
                    return
                }
                index += 1
            }
            @panic($"there is no pass called `{name}`")
        }
    }
}
```

`add[T]` moves the pass to the heap, so its address is stable, and hands back a
`ref T`. A game keeps that reference to change a setting later:

```lilac
fog: ref FogPass = ref renderer.add[FogPass]("fog", FogPass.new(tools, FogSettings.DEFAULT))
fog.settings.density = 0.002
```

`render_only` runs one pass by itself, on the assumption that a full frame has
already published what it reads. That's what makes per-pass timing possible on an
API without timestamp queries, as chapter 21 shows.

## Adding a pass of your own

Here's all you need to know to write a pass, which is about to become routine:

```lilac
MyPass: structure {
    private {
        program: ref Program
        output: Texture
    }

    new: function (tools: Tools) MyPass => MyPass {
        program = ref tools.library.compute("My.comp")
        output = tools.target(SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, FINAL_W, FINAL_H)
    }

    run: function (self, frame: ref Frame) nothing {
        frame.read(ref self.program, "color")
        self.program.image("output", self.output)
        self.program.dispatch(ref frame.cmd, self.output.width, self.output.height)
        frame.board.publish("color", self.output)
    }
}
```

The next chapters are eight of these.

## The picture so far

The frame runs in this order, each step publishing textures for the next:

```text
g-buffer     albedo  normal  light  surface
light field  air  sdf  cascade0  sun
sky          background
clouds       background (replaces)
shade        color
fog          color (replaces)
water        color (replaces)
post         final
```

World coordinates throughout: **x right, y down, z away from the camera.** Normals
have z pointing at the camera. One world unit is one final pixel at z = 0.
