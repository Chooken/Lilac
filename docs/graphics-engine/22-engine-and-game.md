# 22. The engine object, and a game

All the pieces exist. This chapter ties them together with the one object a game holds,
then writes a small game: the test scene whose pictures you've been looking at, a flight
across the open world, and a custom pass the engine has never heard of.

## The Engine

`Engine` does what's tedious and has to be done in a specific order: creating the device,
opening a window, building the passes, tearing it all down again.

```lilac
// file: src/Engine/engine.lilac
using Standard
using Standard.C
using Standard.Heap
using SDL.C
using Gpu
using Shaders
using Render

EngineSettings: structure {
    title: CString
    /// Prefer the integrated GPU.
    low_power: Bool
    /// G-buffer pixels per final pixel: 2 smooths edges, 1 keeps them crisp.
    scale: Int
    /// False opens no window: for tests and tools.
    windowed: Bool
}

/// The one object a game holds: the device, the shaders and the frame. The
/// game calls it; it never calls the game.
Engine: structure {
    tools: Tools
    renderer: Renderer
    /// Refilled each frame with what changes per frame.
    uploader: Uploader

    private {
        library: ref ShaderLibrary
        window: ref SDL_Window
        presenter: Optional[Presenter]
        clock_start: Uint64
        clock_frequency: Uint64
        quit: Bool
        event: SDL_Event
    }
```

Starting up means asking SDL for a device that accepts the shader formats we can
provide. The shader library goes on the heap since `Tools` and every `Program` point at
it. A `Presenter` exists only if there's a window, so the same code can run headless for
tests and capture.

```lilac
// file: src/Engine/engine.lilac
    start: function (settings: EngineSettings) engine: Engine {
        if not SDL_Init(SDL_INIT_VIDEO) {
            die("SDL_Init")
        }
        props: SDL_PropertiesID = SDL_CreateProperties()
        SDL_SetBooleanProperty(props, SDL_PROP_GPU_DEVICE_CREATE_SHADERS_SPIRV_BOOLEAN, true)
        SDL_SetBooleanProperty(props, SDL_PROP_GPU_DEVICE_CREATE_SHADERS_MSL_BOOLEAN, true)
        SDL_SetBooleanProperty(props, SDL_PROP_GPU_DEVICE_CREATE_PREFERLOWPOWER_BOOLEAN, settings.low_power)
        device: ref SDL_GPUDevice = ref SDL_CreateGPUDeviceWithProperties(props)
        if is_null[SDL_GPUDevice](ref device) {
            die("SDL_CreateGPUDevice")
        }

        // `Tools` and the programs point at the library, so it never moves.
        library: ref ShaderLibrary = ref get_default_allocator().create[ShaderLibrary](ShaderLibrary.create(ref device))
        tools: Tools = Tools.create(ref device, ref library, settings.scale)

        window: ref SDL_Window = ref null[SDL_Window]()
        presenter: Optional[Presenter] = .None
        if settings.windowed {
            window = ref SDL_CreateWindow(settings.title, to_i32(VIEW_W * 4), to_i32(VIEW_H * 4), SDL_WINDOW_RESIZABLE)
            if is_null[SDL_Window](ref window) {
                die("SDL_CreateWindow")
            }
            presenter = .Some(Presenter.create(tools, ref window))
        }

        engine = Engine {
            tools = tools
            renderer = Renderer.new()
            uploader = Uploader.create(ref device, 1048576)
            library = ref library
            window = ref window
            presenter = presenter
            clock_start = SDL_GetPerformanceCounter()
            clock_frequency = SDL_GetPerformanceFrequency()
            quit = false
            event = SDL_Event.common(SDL_CommonEvent { type = 0, reserved = 0, timestamp = 0 })
        }
        add_standard_passes(ref engine.renderer, tools)
    }
```

And the frame's public face. Read the comment: **the game calls the engine, and the
engine never calls the game.** There are no callbacks, no inheritance, no virtual
`update()`. The game has a loop that decides what to do.

```lilac
// file: src/Engine/engine.lilac
    /// Handles the window's events and picks up edited shaders. False once
    /// the player has closed the window.
    next_frame: function (self) running: Bool {
        loop if SDL_PollEvent(ref self.event) {
            if self.event.quit.type == SDL_EVENT_QUIT {
                self.quit = true
            }
        }
        self.library.reload_changed()
        running = not self.quit
    }

    /// Seconds since `start`.
    seconds: function (self: readonly Engine) Float32 =>
        ((SDL_GetPerformanceCounter() - self.clock_start).to_float64_rounded() / self.clock_frequency.to_float64_rounded()).to_float32_rounded()

    /// A command buffer for this frame: record uploads into it, then `show`.
    begin: function (self) cmd: ref SDL_GPUCommandBuffer {
        cmd = ref SDL_AcquireGPUCommandBuffer(ref self.tools.device)
    }

    /// Records the frame, puts it on the window and submits. `camera` may
    /// be anywhere: the picture is drawn at a whole pixel, and the leftover
    /// fraction is taken up when it is shown.
    show: function (self, cmd: ref SDL_GPUCommandBuffer, camera: Vec2, time: Float32, lighting: Lighting, water: WaterBody, scene: ref SceneBuffers) nothing {
        snapped: Snapped = snap_camera(camera)
        self.renderer.render(ref cmd, self.tools, View.at(snapped.camera, time), lighting, water, ref scene)
        if self.presenter.get_ref() -> presenter: ref Presenter {
            presenter.present(ref cmd, self.renderer.picture(), snapped.fraction)
        }
        SDL_SubmitGPUCommandBuffer(ref cmd)
    }

    /// Debug builds: writes every shader to `assets/shaders` for Release.
    cook_shaders: function (self) nothing {
        self.library.cook_all()
    }
```

Tear-down runs in `@on_drop`, in the only order that works. Wait for the GPU, release
what depends on the device, and only then release the device. Because it's a hook, you
can't forget to do it.

```lilac
// file: src/Engine/engine.lilac
    @on_drop: function (self) nothing {
        device: ref SDL_GPUDevice = ref self.tools.device
        SDL_WaitForGPUIdle(ref device)
        if self.presenter.get_ref() -> presenter: ref Presenter {
            presenter.release()
        }
        self.uploader.release()
        self.tools.release()
        self.library.release()
        get_default_allocator().destroy[ShaderLibrary](ref self.library)
        if not is_null[SDL_Window](ref self.window) {
            SDL_ReleaseWindowFromGPUDevice(ref device, ref self.window)
            SDL_DestroyWindow(ref self.window)
        }
        SDL_DestroyGPUDevice(ref device)
        SDL_Quit()
    }
}
```

## A scene

The test scene is programmer art, and is here as an example of how to use the book. It
creates shapes (each with a normal style), then lays out instances. Occluders go first,
and everything else after, as the renderer expects. The rest of this function shows
walls, a facet, parallax backdrops, a tree, and a walk along the ground placing grass.

```lilac
// file: src/scene.lilac
/// Every instance of the test scene: what stops light first.
TestScene: structure {
    book: ShapeBook
    instances: List[InstanceData]
    occluder_count: Int
    skin: List[SkinVertex]
    characters: List[SkinnedDraw]
}

build_test_scene: function () scene: TestScene {
    book: ShapeBook = ShapeBook.new()
    rough: NormalStyle { profile = .Round, radius = 10.0, strength = 0.9, noise_scale = 0.09, noise_strength = 1.6 }
    soft: NormalStyle { profile = .Round, radius = 14.0, strength = 0.5, noise_scale = 0.05, noise_strength = 0.5 }
    stone: NormalStyle { profile = .Bevel, radius = 6.0, strength = 0.8, noise_scale = 0.12, noise_strength = 0.8 }
    smooth: NormalStyle { profile = .Round, radius = 4.0, strength = 1.0, noise_scale = 1.0, noise_strength = 0.0 }

    first: Int = book.mark()
    book.ridge(-800.0, 800.0, 16.0, 400.0, ref terrain_y)
    terrain: Uint32 = book.finish(first, 48, 1.0, rough)

    first = book.mark()
    book.rectangle(Vec2.of(-30.0, -60.0), Vec2.of(10.0, 80.0))
    wall: Uint32 = book.finish(first, 4, 1.0, stone)

    first = book.mark()
    book.rectangle(Vec2.of(0.0, -60.0), Vec2.of(120.0, 80.0))
    wall_side: Uint32 = book.finish(first, 4, 1.0, stone)

    first = book.mark()
    book.rectangle(Vec2.of(0.0, 0.0), Vec2.of(40.0, 16.0))
    beam: Uint32 = book.finish(first, 4, 1.0, stone)

    first = book.mark()
    book.circle(Vec2.of(0.0, 0.0), 6.0, 1.0)
    disc: Uint32 = book.finish(first, 4, 2.0, smooth)

    first = book.mark()
    book.quad(Vec2.of(-1.4, 0.0), Vec2.of(-0.6, -7.0), Vec2.of(1.6, -14.0))
    book.quad(Vec2.of(1.6, -14.0), Vec2.of(1.4, -6.0), Vec2.of(1.4, 0.0))
    book.line(Vec2.of(1.4, 0.0), Vec2.of(-1.4, 0.0))
    blade: Uint32 = book.finish(first, 4, 4.0, smooth)

    first = book.mark()
    book.ridge(-1000.0, 1200.0, 32.0, 300.0, ref far_hills_y)
    far_hills: Uint32 = book.finish(first, 24, 0.5, soft)

    first = book.mark()
    book.ridge(-800.0, 1000.0, 24.0, 300.0, ref middle_hills_y)
    middle_hills: Uint32 = book.finish(first, 24, 0.5, soft)

    first = book.mark()
    book.ridge(-400.0, 700.0, 12.0, 260.0, ref near_bushes_y)
    near_bushes: Uint32 = book.finish(first, 24, 0.5, rough)

    // A tree: a trunk and two branches, and scalloped clumps of leaves.
    first = book.mark()
    book.quad(Vec2.of(-8.0, 2.0), Vec2.of(-3.0, -22.0), Vec2.of(-4.0, -50.0))
    book.quad(Vec2.of(-4.0, -50.0), Vec2.of(-8.0, -70.0), Vec2.of(-26.0, -86.0))
    book.line(Vec2.of(-26.0, -86.0), Vec2.of(-22.0, -90.0))
    book.quad(Vec2.of(-22.0, -90.0), Vec2.of(-6.0, -72.0), Vec2.of(0.0, -60.0))
    book.quad(Vec2.of(0.0, -60.0), Vec2.of(8.0, -76.0), Vec2.of(20.0, -92.0))
    book.line(Vec2.of(20.0, -92.0), Vec2.of(24.0, -88.0))
    book.quad(Vec2.of(24.0, -88.0), Vec2.of(8.0, -70.0), Vec2.of(5.0, -48.0))
    book.quad(Vec2.of(5.0, -48.0), Vec2.of(4.0, -22.0), Vec2.of(9.0, 2.0))
    book.line(Vec2.of(9.0, 2.0), Vec2.of(-8.0, 2.0))
    trunk: Uint32 = book.finish(first, 12, 1.0, NormalStyle { profile = .Round, radius = 6.0, strength = 1.0, noise_scale = 0.3, noise_strength = 0.6 })

    first = book.mark()
    book.scallop(Vec2.of(0.0, 0.0), 26.0, 11, 0.28)
    clump: Uint32 = book.finish(first, 12, 1.0, NormalStyle { profile = .Round, radius = 26.0, strength = 1.1, noise_scale = 0.22, noise_strength = 1.0 })

    // An arm: one outline, bent by moving a proxy mesh.
    first = book.mark()
    book.quad(Vec2.of(0.0, -6.0), Vec2.of(30.0, -9.0), Vec2.of(60.0, -3.0))
    book.quad(Vec2.of(60.0, -3.0), Vec2.of(66.0, 0.0), Vec2.of(60.0, 3.0))
    book.quad(Vec2.of(60.0, 3.0), Vec2.of(30.0, 9.0), Vec2.of(0.0, 6.0))
    book.quad(Vec2.of(0.0, 6.0), Vec2.of(-6.0, 0.0), Vec2.of(0.0, -6.0))
    arm: Uint32 = book.finish(first, 8, 2.0, smooth)
    skin: List[SkinVertex] = List[SkinVertex].new()
    arm_vertices: Uint32 = add_limb_mesh(ref skin, Vec2.of(-7.0, -10.0), Vec2.of(67.0, 10.0), 16, 30.0, 8.0)
    characters: List[SkinnedDraw] = List[SkinnedDraw].new()
    characters.add(SkinnedDraw {
        first_vertex = 0
        vertex_count = arm_vertices
        first_bone = 0
        shape = arm
        material = MATERIAL_SOIL
        flags = FLAG_OCCLUDER
        z0 = 0.0
        color = rgb(0.75, 0.35, 0.30)
    })

    instances: List[InstanceData] = List[InstanceData].new()

    // What stops light.
    instances.add(book.instance(terrain, MATERIAL_SOIL, FLAG_OCCLUDER, rgb(0.40, 0.30, 0.22)))
    instances.add(book.instance(wall, MATERIAL_STONE, FLAG_OCCLUDER, rgb(0.55, 0.53, 0.50)))
    i: Int = 0
    loop if i < 6 {
        item: InstanceData = book.instance(beam, MATERIAL_STONE, FLAG_OCCLUDER, rgb(0.35, 0.30, 0.26))
        item.translate = Vec2.of(to_f32(i) * 72.0 - 20.0, -130.0)
        instances.add(item)
        i += 1
    }
    lamp: InstanceData = book.instance(disc, MATERIAL_LAMP, FLAG_OCCLUDER, rgb(1.0, 0.62, 0.25))
    lamp.translate = Vec2.of(92.0, 22.0)
    instances.add(lamp)
    lamp.translate = Vec2.of(214.0, 40.0)
    lamp.color = rgb(0.35, 0.65, 1.0)
    instances.add(lamp)
    lamp.translate = Vec2.of(150.0, 150.0)
    lamp.color = rgb(0.5, 1.0, 0.6)
    instances.add(lamp)
    occluder_count: Int = instances.get_count()

    // What only the camera sees.
    side: InstanceData = book.instance(wall_side, MATERIAL_STONE, 0, rgb(0.42, 0.40, 0.38))
    side.axis_x = Vec2.of(0.0, 0.0)
    side.z_per_x = 1.0
    side.translate = Vec2.of(10.0, 0.0)
    instances.add(side)

    // The tree stands on the right bank.
    tree_foot: Vec2 = Vec2.of(292.0, terrain_y(292.0))
    bark: InstanceData = book.instance(trunk, MATERIAL_BARK, 0, rgb(0.42, 0.28, 0.18))
    bark.translate = tree_foot
    bark.z0 = -2.0
    instances.add(bark)
    leaves: Vec4 = rgb(0.30, 0.52, 0.16)
    instances.add(leaf_clump(book, clump, tree_foot + Vec2.of(-44.0, -86.0), 0.70, -1.0, leaves))
    instances.add(leaf_clump(book, clump, tree_foot + Vec2.of(46.0, -92.0), 0.75, -1.0, leaves))
    instances.add(leaf_clump(book, clump, tree_foot + Vec2.of(-26.0, -112.0), 1.0, -5.0, leaves))
    instances.add(leaf_clump(book, clump, tree_foot + Vec2.of(26.0, -118.0), 1.05, -6.0, leaves))
    instances.add(leaf_clump(book, clump, tree_foot + Vec2.of(0.0, -140.0), 1.0, -8.0, leaves))
    backdrop: InstanceData = book.instance(far_hills, MATERIAL_DISTANT, 0, rgb(0.30, 0.38, 0.50))
    backdrop.z0 = 900.0
    instances.add(backdrop)
    backdrop = book.instance(middle_hills, MATERIAL_DISTANT, 0, rgb(0.24, 0.34, 0.30))
    backdrop.z0 = 320.0
    instances.add(backdrop)
    backdrop = book.instance(near_bushes, MATERIAL_DISTANT, 0, rgb(0.05, 0.07, 0.05))
    backdrop.z0 = -150.0
    backdrop.translate = Vec2.of(0.0, 60.0)
    instances.add(backdrop)

    // Clutter: a deterministic walk along the ground.
    random: Random = Random.of(20241 as Uint32)
    x: Float32 = -500.0
    loop if x < 700.0 {
        y: Float32 = terrain_y(x)
        slope: Float32 = (terrain_y(x + 2.0) - terrain_y(x - 2.0)) / 4.0
        if slope.abs() < 0.6 {
            scale: Float32 = random.between(0.6, 1.3)
            angle: Float32 = random.between(-0.35, 0.35) + slope.atan()
            c: Float32 = angle.cos() * scale
            s: Float32 = angle.sin() * scale
            item: InstanceData = book.instance(blade, MATERIAL_LEAF, 0, rgb(random.between(0.2, 0.35), random.between(0.42, 0.6), random.between(0.12, 0.22)))
            item.axis_x = Vec2.of(c, s)
            item.axis_y = Vec2.of(-s, c)
            item.translate = Vec2.of(x, y + 1.5)
            item.z0 = random.between(-18.0, 4.0)
            instances.add(item)
        }
        x += random.between(1.0, 5.0)
    }

    scene = TestScene { book = book, instances = instances, occluder_count = occluder_count, skin = skin, characters = characters }
}
```

The arm's bones are computed every frame, and written straight into the upload buffer.

```lilac
// file: src/scene.lilac
/// The arm's two bones at `time`, into `poses`.
pose_arm: function (poses: ref unknown, time: Float32) nothing {
    root: Vec2 = Vec2.of(100.0, -10.0)
    shoulder: Float32 = 0.5 + 0.35 * (time * 1.7).sin()
    elbow: Float32 = 1.1 + 0.5 * (time * 2.3).sin()
    upper: BonePose = BonePose.about(Vec2.of(0.0, 0.0), root, shoulder)
    joint: Vec2 = Vec2.of(30.0, 0.0)
    lower: BonePose = BonePose.about(joint, upper.apply(joint), shoulder + elbow)
    @write(poses as ref BonePose, upper)
    @write(@ptr_add(poses, @size_of(BonePose)) as ref BonePose, lower)
}
```

## A game

Here's a game, as far as the engine is concerned: an object that owns its scene and asks
the engine to show it. This replaces the `main.lilac` from chapter 1.

```lilac
// file: src/main.lilac (replaces the earlier file)
using Standard
using Standard.C
using Standard.Collections
using Standard.Io
using Standard.Os as Os
using SDL.C
using Gpu
using Shaders
using Curves
using Render
using Engine
using World

/// A game, as far as the engine is concerned: an object that owns its scene
/// and asks the engine to show it.
Demo: structure {
    scene: SceneBuffers
    lighting: Lighting
    water: WaterBody

    new: function (engine: ref Engine, painted: Bool) demo: Demo {
        test: TestScene = build_test_scene()
        print_line($"{test.instances.get_count()} instances, {test.occluder_count} occluders, {test.book.curves.get_count()} curves")
        demo = Demo {
            scene = SceneBuffers.create(engine.tools, test.book, test.instances, test.occluder_count, material_table(painted), test.skin, 2, test.characters)
            lighting = Lighting.daytime(if painted then Style.PAINTED else Style.REALISTIC)
            water = pond(painted)
        }
    }

    /// Queues this frame's bone poses for the GPU.
    upload_bones: function (self, engine: ref Engine, cmd: ref SDL_GPUCommandBuffer, time: Float32) nothing {
        engine.uploader.begin()
        at: Uint32 = engine.uploader.reserve(byte_size[BonePose](2))
        pose_arm(engine.uploader.at(at), time)
        engine.uploader.end()
        copy: ref SDL_GPUCopyPass = ref SDL_BeginGPUCopyPass(ref cmd)
        engine.uploader.to_buffer[BonePose](ref copy, at, self.scene.bones)
        SDL_EndGPUCopyPass(ref copy)
    }

    /// One frame of play.
    play: function (self, engine: ref Engine) nothing {
        time: Float32 = engine.seconds()
        camera: Vec2 = Vec2.of(120.0 + time * 13.3, 20.0 + 30.0 * (time * 0.7).sin())
        cmd: ref SDL_GPUCommandBuffer = ref engine.begin()
        self.upload_bones(ref engine, ref cmd, time)
        engine.show(ref cmd, camera, time, self.lighting, self.water, ref self.scene)
    }
```

`capture` runs the frame 24 times before reading it, so that the bounced light can
settle. In a running game that's invisible, and in a screenshot it's the difference
between the right brightness and too dark.

```lilac
// file: src/main.lilac
    /// Renders a view until the bounced light has settled, and saves it.
    capture: function (self, engine: ref Engine, camera: Vec2, name: readonly String) nothing {
        profiler: Profiler = Profiler.new(ITERATIONS)
        view: View = View.at(camera, 1.0)
        cmd: ref SDL_GPUCommandBuffer = ref engine.begin()
        self.upload_bones(ref engine, ref cmd, view.time)
        i: Int = 0
        loop if i < ITERATIONS {
            engine.renderer.render(ref cmd, engine.tools, view, self.lighting, self.water, ref self.scene)
            i += 1
        }
        back: Readback[Uint32] = Readback[Uint32].create(ref engine.tools.device, to_u32(FINAL_W * FINAL_H))
        copy: ref SDL_GPUCopyPass = ref SDL_BeginGPUCopyPass(ref cmd)
        back.from_texture(ref copy, engine.renderer.picture())
        SDL_EndGPUCopyPass(ref copy)
        print_line($"{name}: {profiler.finish(ref engine.tools.device, ref cmd).fixed(2)} ms per frame")
        path: List[CChar] = c_text($"{name}.bmp")
        save_bmp(ref back.map() as ref unknown, FINAL_W, FINAL_H, as_cstring(ref path))
        back.unmap()
    }

    measure: function (self, engine: ref Engine, camera: Vec2) nothing {
        Profiler.new(ITERATIONS).measure_passes(ref engine.renderer, engine.tools, View.at(camera, 1.0), self.lighting, self.water, ref self.scene)
    }
}

ITERATIONS: Int => 24
```

```lilac
// file: src/main.lilac
pond: function (painted: Bool) WaterBody => WaterBody {
    left = 29.0
    right = 251.0
    level = 78.0
    z_near = -40.0
    z_far = 200.0
    extinction = Vec4.of(0.030, 0.011, 0.008, 0.0)
    scatter = Vec4.of(0.05, 0.16, 0.18, 0.0)
    line = if painted then Vec4.of(0.62, 0.92, 0.88, 1.0) else Vec4.of(0.72, 0.80, 0.82, 1.0)
}
```

## A pass the engine has never heard of

This is what modularity buys you. The game adds a vignette, which reads `color`, darkens
the corners and publishes `color`. Nothing else needs to change.

```lilac
// file: src/main.lilac
/// A pass the engine has never heard of: it reads `color`, darkens the
/// corners, and publishes the result as `color`.
VignettePass: structure {
    strength: Float32

    private {
        program: ref Program
        output: Texture
    }

    new: function (tools: Tools, strength: Float32) VignettePass => VignettePass {
        strength = strength
        program = ref tools.library.compute("Vignette.comp")
        output = tools.target(SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, FINAL_W, FINAL_H)
    }

    run: function (self, frame: ref Frame) nothing {
        self.program.set[Vec2]("half_view", half_view())
        self.program.set[Float32]("strength", self.strength)
        frame.read(ref self.program, "color")
        self.program.image("output", self.output)
        self.program.dispatch(ref frame.cmd, self.output.width, self.output.height)
        frame.board.publish("color", self.output)
    }
}
```

```slang
// file: shaders/Vignette.comp.slang
// A game's own pass: darkens the corners of `color`.
struct VignetteParams {
    float2 half_view;
    float strength;
};

ConstantBuffer<VignetteParams> params;
Sampler2D<float4> color;
[format("rgba16f")] RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float4 pixel = color.Load(int3(id.xy, 0));
    float2 from_centre = (float2(id.xy) + 0.5 - params.half_view) / params.half_view;
    float fall = saturate(1.0 - dot(from_centre, from_centre) * 0.5 * params.strength);
    output[id.xy] = float4(pixel.rgb * fall, pixel.a);
}
```

Here's the part that matters: `render_variations`, below, takes passes away and adds one
in, on a running engine, with no engine change.

![With clouds off](images/without_clouds.png)

*Clouds disabled. `background` is just the sky, and the shade pass doesn't know.*

![With fog and water off](images/without_fog_or_water.png)

*Fog and water disabled. The post pass reads what shade published.*

![With a vignette](images/with_vignette.png)

*The game's own pass, added before `post`, at a strength the game changed afterwards
through the `ref` that `add_before` gave back.*

```lilac
// file: src/main.lilac
/// The three test views, in one style, on a fresh engine.
render_style: function (low_power: Bool, scale: Int, painted: Bool, prefix: readonly String) nothing {
    engine: Engine = Engine.start(EngineSettings { title = CString.literal("Lilac engine\x00"), low_power = low_power, scale = scale, windowed = false })
    print_line($"driver: {SDL_GetGPUDeviceDriver(ref engine.tools.device)}, low power requested: {low_power}")
    demo: Demo = Demo.new(ref engine, painted)
    demo.capture(ref engine, Vec2.of(140.0, 0.0), $"{prefix}above")
    demo.capture(ref engine, Vec2.of(140.0, 78.0), $"{prefix}waterline")
    demo.capture(ref engine, Vec2.of(140.0, 130.0), $"{prefix}below")
    demo.measure(ref engine, Vec2.of(140.0, 0.0))
    demo.scene.release(ref engine.tools.device)
    engine.cook_shaders()
}

/// Proves the passes are independent: take some away, add one in.
render_variations: function () nothing {
    engine: Engine = Engine.start(EngineSettings { title = CString.literal("Lilac engine\x00"), low_power = false, scale = 1, windowed = false })
    demo: Demo = Demo.new(ref engine, true)
    camera: Vec2 = Vec2.of(140.0, 0.0)
    engine.renderer.set_enabled("clouds", false)
    demo.capture(ref engine, camera, "without_clouds")
    engine.renderer.set_enabled("clouds", true)
    engine.renderer.set_enabled("fog", false)
    engine.renderer.set_enabled("water", false)
    demo.capture(ref engine, camera, "without_fog_or_water")
    engine.renderer.set_enabled("fog", true)
    engine.renderer.set_enabled("water", true)
    vignette: ref VignettePass = ref engine.renderer.add_before[VignettePass]("post", "vignette", VignettePass.new(engine.tools, 0.9))
    vignette.strength = 1.4
    demo.capture(ref engine, camera, "with_vignette")
    demo.scene.release(ref engine.tools.device)
}

/// A window, the camera drifting, for `seconds`.
run_window: function (seconds: Float32) nothing {
    engine: Engine = Engine.start(EngineSettings { title = CString.literal("Lilac engine\x00"), low_power = false, scale = 1, windowed = true })
    demo: Demo = Demo.new(ref engine, true)
    frames: Int = 0
    loop if engine.next_frame() and engine.seconds() < seconds {
        demo.play(ref engine)
        frames += 1
    }
    print_line($"{frames} frames in {seconds} seconds")
    demo.scene.release(ref engine.tools.device)
}
```

Each mode is an environment variable, because native Windows programs have no
command-line arguments.

```lilac
// file: src/main.lilac
/// Native Windows passes no arguments, so a mode is an environment variable.
has_variable: function (name: @byte_buffer) found: Bool {
    buffer: @array(@bit8, 8) = @array(@bit8, 8) {}
    found = Os.environment_variable(name, ref @array_at(ref buffer, 0x0), 0x8).is_some()
}

main: function () nothing {
    if has_variable("ENGINE_OPEN_WORLD") {
        run_open_world(true, has_variable("ENGINE_LOW_POWER"))
    } else if has_variable("ENGINE_WINDOW") {
        run_window(5.0)
    } else {
        render_style(false, 2, false, "")
        render_style(false, 1, true, "painted_")
        render_style(true, 2, false, "low_")
        render_style(true, 1, true, "low_painted_")
        render_variations()
    }
}
```

## The open world demo

The second demo has what a streamed game needs: a permanent book of props, and a source
of chunks.

```lilac
// file: src/open_world_demo.lilac
using Standard
using Standard.C
using Standard.Collections
using Standard.Hash
using Standard.Io
using SDL.C
using Gpu
using Shaders
using Curves
using Render
using Engine
using World

/// The props book: what every chunk's instances can name. It never unloads.
Props: structure {
    book: ShapeBook
    blade: Uint32
    lamp: Uint32
    trunk: Uint32
    clump: Uint32
    wall: Uint32
    wall_side: Uint32
    far_hills: Uint32
    middle_hills: Uint32

    build: function () props: Props {
        book: ShapeBook = ShapeBook.in_atlas(WORLD_ATLAS_W, WORLD_ATLAS_H, PROPS_ROOM_W, PROPS_ROOM_H)
        smooth: NormalStyle { profile = .Round, radius = 4.0, strength = 1.0, noise_scale = 1.0, noise_strength = 0.0 }
        stone: NormalStyle { profile = .Bevel, radius = 6.0, strength = 0.8, noise_scale = 0.12, noise_strength = 0.8 }
        soft: NormalStyle { profile = .Round, radius = 14.0, strength = 0.5, noise_scale = 0.05, noise_strength = 0.5 }

        first: Int = book.mark()
        book.quad(Vec2.of(-1.4, 0.0), Vec2.of(-0.6, -7.0), Vec2.of(1.6, -14.0))
        book.quad(Vec2.of(1.6, -14.0), Vec2.of(1.4, -6.0), Vec2.of(1.4, 0.0))
        book.line(Vec2.of(1.4, 0.0), Vec2.of(-1.4, 0.0))
        blade: Uint32 = book.finish(first, 4, 4.0, smooth)

        first = book.mark()
        book.circle(Vec2.of(0.0, 0.0), 6.0, 1.0)
        lamp: Uint32 = book.finish(first, 4, 2.0, smooth)

        first = book.mark()
        book.rectangle(Vec2.of(-30.0, -60.0), Vec2.of(10.0, 80.0))
        wall: Uint32 = book.finish(first, 4, 1.0, stone)

        first = book.mark()
        book.rectangle(Vec2.of(0.0, -60.0), Vec2.of(120.0, 80.0))
        wall_side: Uint32 = book.finish(first, 4, 1.0, stone)

        first = book.mark()
        book.quad(Vec2.of(-8.0, 2.0), Vec2.of(-3.0, -22.0), Vec2.of(-4.0, -50.0))
        book.quad(Vec2.of(-4.0, -50.0), Vec2.of(-8.0, -70.0), Vec2.of(-26.0, -86.0))
        book.line(Vec2.of(-26.0, -86.0), Vec2.of(-22.0, -90.0))
        book.quad(Vec2.of(-22.0, -90.0), Vec2.of(-6.0, -72.0), Vec2.of(0.0, -60.0))
        book.quad(Vec2.of(0.0, -60.0), Vec2.of(8.0, -76.0), Vec2.of(20.0, -92.0))
        book.line(Vec2.of(20.0, -92.0), Vec2.of(24.0, -88.0))
        book.quad(Vec2.of(24.0, -88.0), Vec2.of(8.0, -70.0), Vec2.of(5.0, -48.0))
        book.quad(Vec2.of(5.0, -48.0), Vec2.of(4.0, -22.0), Vec2.of(9.0, 2.0))
        book.line(Vec2.of(9.0, 2.0), Vec2.of(-8.0, 2.0))
        trunk: Uint32 = book.finish(first, 12, 1.0, NormalStyle { profile = .Round, radius = 6.0, strength = 1.0, noise_scale = 0.3, noise_strength = 0.6 })

        first = book.mark()
        book.scallop(Vec2.of(0.0, 0.0), 26.0, 11, 0.28)
        clump: Uint32 = book.finish(first, 12, 1.0, NormalStyle { profile = .Round, radius = 26.0, strength = 1.1, noise_scale = 0.22, noise_strength = 1.0 })

        first = book.mark()
        book.ridge(-3000.0, 12000.0, 64.0, 400.0, ref far_hills_y)
        far_hills: Uint32 = book.finish(first, 24, 0.1, soft)

        first = book.mark()
        book.ridge(-3000.0, 12000.0, 48.0, 400.0, ref middle_hills_y)
        middle_hills: Uint32 = book.finish(first, 24, 0.1, soft)

        props = Props {
            book = book
            blade = blade
            lamp = lamp
            trunk = trunk
            clump = clump
            wall = wall
            wall_side = wall_side
            far_hills = far_hills
            middle_hills = middle_hills
        }
    }

    /// The layers drawn wherever the camera goes.
    backdrops: function (self: readonly Props) items: List[InstanceData] {
        items = List[InstanceData].new()
        far: InstanceData = self.book.instance(self.far_hills, MATERIAL_DISTANT, 0, rgb(0.30, 0.38, 0.50))
        far.z0 = 900.0
        items.add(far)
        middle: InstanceData = self.book.instance(self.middle_hills, MATERIAL_DISTANT, 0, rgb(0.24, 0.34, 0.30))
        middle.z0 = 320.0
        items.add(middle)
    }
}
```

`TestWorld` is a `ChunkSource`, built from one function of the chunk's key. `load` runs on
a worker thread. It only reads `props` and the clutter rules, which don't change, and
creates its own output.

```lilac
// file: src/open_world_demo.lilac
/// A `ChunkSource` that makes the world up: the same function of the key
/// every time. A shipped game cooks these to files with `ChunkFiles`.
TestWorld: structure {
    props: ref Props
    clutter: Clutter

    /// Terrain sample spacing: multiples of it are shared by every chunk,
    /// so two neighbours cut the very same curves.
    STEP: Float32 => 16.0

    load: function (self, key: ChunkKey) chunk: ChunkData {
        box: Rect = key.box()
        book: ShapeBook = ShapeBook.in_atlas(WORLD_ATLAS_W, WORLD_ATLAS_H, CELL_SIZE, CELL_SIZE)

        // The whole ground past the chunk's edges, then the part inside.
        left: Float32 = ((box.low.x - 64.0) / STEP).floor() * STEP
        right: Float32 = ((box.high.x + 64.0) / STEP).ceil() * STEP
        whole_first: Int = book.mark()
        book.ridge(left, right, STEP, box.high.y + 256.0, ref terrain_y)
        whole_count: Int = book.mark() - whole_first
        first: Int = book.mark()
        clip_into(ref book, whole_first, whole_count, box)
        count: Int = book.mark() - first
        if count == 0 as Int {
            chunk = ChunkData.empty(key, book)
            return
        }
        rough: NormalStyle { profile = .Round, radius = 10.0, strength = 0.9, noise_scale = 0.09, noise_strength = 1.6 }
        terrain: Uint32 = book.finish_within(first, 32, 1.0, rough, box.low, box.high)
        book.bake_from(whole_first, whole_count)

        chunk = ChunkData.empty(key, book)
        ground: InstanceData = chunk.book.instance(terrain, MATERIAL_SOIL, FLAG_OCCLUDER, rgb(0.40, 0.30, 0.22))
        ground.shape = terrain + LOCAL_SHAPE
        chunk.instances.add(ground)
        chunk.occluder_count = 1

        // Only the chunk that holds the surface gets anything standing on it.
        middle: Float32 = (box.low.x + box.high.x) * 0.5
        if box.contains(Vec2.of(middle, terrain_y(middle))) {
            self.furnish(ref chunk, box)
            self.clutter.scatter(self.props.book, key, box, chunk.book.curves, first, count, ref chunk.instances)
        }
    }

    private {
```

```lilac
// file: src/open_world_demo.lilac
        /// Lamps and trees, placed by a generator seeded from the chunk.
        furnish: function (self, chunk: ref ChunkData, box: Rect) nothing {
            key_bytes: UnsafeSlice[Byte] = UnsafeSlice[Byte].new(ref chunk.key as ref unknown as ref Byte, (@size_of(ChunkKey) as Uint).to_int_wrapping())
            random: Random = Random.of((Wyhash.hash(0x51, key_bytes) as Uint64).to_uint32_wrapping())
            props: readonly Props = ref self.props

            lamp_x: Float32 = random.between(box.low.x + 40.0, box.high.x - 40.0)
            lamp: InstanceData = props.book.instance(props.lamp, MATERIAL_LAMP, FLAG_OCCLUDER, rgb(1.0, random.between(0.4, 0.8), 0.25))
            lamp.translate = Vec2.of(lamp_x, terrain_y(lamp_x) - 34.0)
            chunk.instances.add(lamp)
            chunk.occluder_count = chunk.instances.get_count()

            foot_x: Float32 = random.between(box.low.x + 60.0, box.high.x - 60.0)
            foot: Vec2 = Vec2.of(foot_x, terrain_y(foot_x))
            bark: InstanceData = props.book.instance(props.trunk, MATERIAL_BARK, 0, rgb(0.42, 0.28, 0.18))
            bark.translate = foot
            bark.z0 = -2.0
            chunk.instances.add(bark)
            leaves: Vec4 = rgb(0.30, 0.52, 0.16)
            chunk.instances.add(leaf_clump(props.book, props.clump, foot + Vec2.of(-44.0, -86.0), 0.70, -1.0, leaves))
            chunk.instances.add(leaf_clump(props.book, props.clump, foot + Vec2.of(46.0, -92.0), 0.75, -1.0, leaves))
            chunk.instances.add(leaf_clump(props.book, props.clump, foot + Vec2.of(-26.0, -112.0), 1.0, -5.0, leaves))
            chunk.instances.add(leaf_clump(props.book, props.clump, foot + Vec2.of(26.0, -118.0), 1.05, -6.0, leaves))
            chunk.instances.add(leaf_clump(props.book, props.clump, foot + Vec2.of(0.0, -140.0), 1.0, -8.0, leaves))
        }
    }
}
```

```lilac
// file: src/open_world_demo.lilac
grass_rule: function (props: readonly Props) ScatterRule => ScatterRule {
    shape = props.blade
    material = MATERIAL_LEAF
    spacing = 3.0
    chance = 0.8
    max_slope = 0.6
    scale_low = 0.6
    scale_high = 1.3
    lean = 0.35
    z_low = -18.0
    z_high = 4.0
    sink = 1.5
    color_low = rgb(0.20, 0.42, 0.12)
    color_high = rgb(0.35, 0.60, 0.22)
}
```

And a flight across it, with a report at the end.

```lilac
// file: src/open_world_demo.lilac
/// Flies across the world as fast as a game ever would, and reports every
/// frame's cost and any chunk that was not there when it was needed.
run_open_world: function (painted: Bool, low_power: Bool) nothing {
    engine: Engine = Engine.start(EngineSettings { title = CString.literal("Lilac engine\x00"), low_power = low_power, scale = 1, windowed = false })
    props: Props = Props.build()
    clutter: Clutter = Clutter.new(0xC0FFEE)
    clutter.rules.add(grass_rule(props))
    clutter.keep_clear.add(Rect { low = Vec2.of(29.0, 0.0), high = Vec2.of(251.0, 400.0) })
    source: TestWorld = TestWorld { props = ref props, clutter = clutter }
    world: World = World.create(engine.tools, props.book, props.backdrops(), material_table(painted), ChunkSource.of[TestWorld](ref source), 2)
    lighting: Lighting = Lighting.daytime(if painted then Style.PAINTED else Style.REALISTIC)
    water: WaterBody = pond(painted)
    profiler: Profiler = Profiler.new(1)

    // Settle: everything around the start is loaded before the flight.
    camera: Vec2 = Vec2.of(-200.0, 40.0)
    settle: Int = 0
    loop if settle < 240 {
        cmd: ref SDL_GPUCommandBuffer = ref engine.begin()
        world.update(ref cmd, camera, Vec2.of(0.0, 0.0))
        profiler.finish(ref engine.tools.device, ref cmd)
        Standard.Os.yield_thread()
        settle += 1
    }
    world.take_upload_count()

    // The flight: 8 world units a frame, a chunk every sixty frames at 60 Hz.
    frames: Int = 0
    holes: Int = 0
    upload_frames: Int = 0
    total_with_upload: Float64 = 0.0
    total_without_upload: Float64 = 0.0
    worst_with_upload: Float64 = 0.0
    worst_without_upload: Float64 = 0.0
    speed: Float32 = 8.0
    loop if frames < 800 {
        cmd: ref SDL_GPUCommandBuffer = ref engine.begin()
        velocity: Vec2 = Vec2.of(speed * 60.0, 0.0)
        world.update(ref cmd, camera, velocity)
        holes += world.holes_in_view(camera)
        engine.renderer.render(ref cmd, engine.tools, View.at(camera, 1.0), lighting, water, ref world.scene)
        cost: Float64 = profiler.finish(ref engine.tools.device, ref cmd)
        uploaded: Int = world.take_upload_count()
        if uploaded > 0 {
            upload_frames += 1
            total_with_upload += cost
            worst_with_upload = worst_with_upload.max(cost)
        } else {
            total_without_upload += cost
            worst_without_upload = worst_without_upload.max(cost)
        }
        camera.x += speed
        frames += 1
    }
    without: Float64 = total_without_upload / (frames - upload_frames).to_float64_rounded()
    with: Float64 = total_with_upload / upload_frames.to_float64_rounded()
    print_line($"open world: {frames} frames, {upload_frames} with a chunk upload, {holes} holes in view")
    print_line($"  frames without an upload: mean {without.fixed(2)} ms, worst {worst_without_upload.fixed(2)} ms")
    print_line($"  frames with an upload: mean {with.fixed(2)} ms, worst {worst_with_upload.fixed(2)} ms")

    // Across a seam between chunks: the picture must not show it.
    camera = Vec2.of(480.0, 40.0)
    let_settle: Int = 0
    loop if let_settle < 60 {
        cmd: ref SDL_GPUCommandBuffer = ref engine.begin()
        world.update(ref cmd, camera, Vec2.of(0.0, 0.0))
        engine.renderer.render(ref cmd, engine.tools, View.at(camera, 1.0), lighting, water, ref world.scene)
        profiler.finish(ref engine.tools.device, ref cmd)
        let_settle += 1
    }
    cmd: ref SDL_GPUCommandBuffer = ref engine.begin()
    world.update(ref cmd, camera, Vec2.of(0.0, 0.0))
    engine.renderer.render(ref cmd, engine.tools, View.at(camera, 1.0), lighting, water, ref world.scene)
    back: Readback[Uint32] = Readback[Uint32].create(ref engine.tools.device, to_u32(FINAL_W * FINAL_H))
    copy: ref SDL_GPUCopyPass = ref SDL_BeginGPUCopyPass(ref cmd)
    back.from_texture(ref copy, engine.renderer.picture())
    SDL_EndGPUCopyPass(ref copy)
    profiler.finish(ref engine.tools.device, ref cmd)
    path: List[CChar] = c_text($"seam.bmp")
    save_bmp(ref back.map() as ref unknown, FINAL_W, FINAL_H, as_cstring(ref path))
    back.unmap()
    world.release()
}
```

The flight ends by saving a picture centred on a chunk boundary, which is the seam
picture in chapter 18.

## Running everything

The headless modes render pictures and print timings. They need no window, so they run
fine in a test script.

```bash
lilac build
```

```bash
build/debug/engine
```

To run it in a window, painted, for five seconds:

```bash
ENGINE_WINDOW=1 build/debug/engine
```

For the open-world flight:

```bash
ENGINE_OPEN_WORLD=1 build/debug/engine
```

Add `ENGINE_LOW_POWER=1` to that to ask for the integrated GPU.

## Shipping

The first Debug run of `render_style` cooks the shaders to `assets/shaders`. Then:

```bash
lilac build --release
```

Put these three things in a folder: the executable from `build/release`, `SDL3.dll`, and
the `assets` folder. That's a complete game: a 730 KB executable that imports only
`SDL3.dll` and two Windows system libraries, with no Slang and no C runtime. In the test
runs, every picture from the default run came out byte-for-byte the same in Release as
in Debug.

Make sure to cook after any shader change. `COOKED_VERSION` guards the format, but
nothing tells a Release build that the source has moved on.
