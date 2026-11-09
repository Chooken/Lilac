# 1. Setting up

This chapter gets a window on the screen, cleared by the GPU, from a Lilac
project laid out the way the rest of the guide expects. Nothing here is
graphics programming yet. It is the plumbing that decides whether the next
chapters are a pleasure or a fight with the linker.

## What you need

- **Lilac**, from this repository. Either a packaged compiler
  (`scripts/package.sh`), or a development build with `LILAC_SYSROOT`
  pointing at a package's `lib/lilac`.
- **SDL 3.2 or later** as a shared library. The bindings in
  `libraries/SDL` are SDL 3.4's, but the engine calls nothing newer than
  3.2. The DLL that sits in `examples/sdl3` is 3.2.20 and works. If you add
  a call to something only 3.4 has, such as `SDL_SavePNG` or
  `SDL_GetGPUDeviceProperties`, the program will refuse to load against a
  3.2 DLL, so upgrade the DLL first.
- **Slang 2026.21** (`slang-*-windows-x86_64.zip`), for `slang.lib` and its
  DLLs. Only Debug builds need Slang at run time. Release builds read
  shaders that Debug already compiled, as chapter 4 explains.
- A GPU that speaks **Vulkan** (Windows, Linux) or **Metal** (macOS). The
  engine asks SDL for SPIR-V and MSL shaders, so on Windows it runs on
  Vulkan, not D3D12.

If you plan to do real shader work, also install the Vulkan SDK for its
validation layers. They catch binding mistakes that otherwise show up as a
black screen. This guide's measurements were made without them, and the
places that matters are noted.

## The project

The guide puts the project at `examples/engine`, beside the other SDL and
Slang examples. The library paths below are relative to that folder.

```toml
# file: lilac.toml
# The engine: curve rendering, radiance cascades, volumetrics, streaming.

[project]
name = "engine"
root = "src"

[build]
target = "host"

[libraries]
Standard = "../../lib/Standard"
Slang = "../../libraries/Slang"
SDL = "../../libraries/SDL"

[link]
args = ["slang.lib", "SDL3.lib"]
```

Both `.lib` files sit next to `lilac.toml`, because a relative `link.args`
entry is relative to the manifest.

On Linux, replace `link.args` with `["-lSDL3", "-lslang"]` and add
`libc = true` under `[link]`. A program that links a shared C library like
SDL has to go through the C runtime there. Linux has not been tried with
this project: everything measured in this guide ran on Windows.

## Import libraries

Windows links against a DLL through an import library. Slang ships
`slang.lib`, so copy that from its release's `lib` folder. SDL's official
release ships one too, but if all you have is a DLL, you can make one with
the tools in the LLVM tree this compiler already needs:

```bash
llvm-readobj --coff-exports SDL3.dll | grep "Name: " | awk '{print $2}' > exports.txt
```

```bash
(echo "LIBRARY SDL3.dll"; echo "EXPORTS"; cat exports.txt) > SDL3.def
```

```bash
llvm-dlltool -m i386:x86-64 -d SDL3.def -l SDL3.lib
```

This exports everything, so you never touch it again. The `examples/sdl3`
project keeps a hand-written `.def` with only what it calls, which is fine
for a demo and tedious for an engine.

At run time, the executable needs these next to it in `build/debug/`:

| File | Size | Needed |
| --- | --- | --- |
| `SDL3.dll` | | always |
| `slang.dll` | 160 KB | Debug |
| `slang-compiler.dll` | 26.7 MB | Debug |
| `slang-glslang.dll` | 6.3 MB | Debug |
| `slang-glsl-module.dll` | 1.5 MB | Debug |
| `slang-llvm.dll` | 84.4 MB | only if a target needs LLVM: not here |
| `slang-rt.dll` | 312 KB | Debug |
| `gfx.dll` | 1.2 MB | no: it is Slang's own graphics layer |

Copying the whole `bin` folder of the Slang release is the easy way, and
nothing in that folder ever reaches a player. The Release executable is
about 730 KB and imports only `SDL3.dll` and two Windows system libraries.

## First light

Before any engine exists, prove that the toolchain, the device and the
window all work. This is the whole program, and later chapters replace it.

```lilac
// file: src/main.lilac
using Standard
using Standard.C
using Standard.Io
using SDL.C

/// A window, cleared by the GPU to one colour, for two seconds.
main: function () nothing {
    if not SDL_Init(SDL_INIT_VIDEO) {
        print_error($"SDL_Init failed: {SDL_GetError()}\n")
        return
    }

    // Saying which shader formats we can supply is how a backend is chosen.
    props: SDL_PropertiesID = SDL_CreateProperties()
    SDL_SetBooleanProperty(props, SDL_PROP_GPU_DEVICE_CREATE_SHADERS_SPIRV_BOOLEAN, true)
    SDL_SetBooleanProperty(props, SDL_PROP_GPU_DEVICE_CREATE_SHADERS_MSL_BOOLEAN, true)
    device: ref SDL_GPUDevice = ref SDL_CreateGPUDeviceWithProperties(props)
    if @ptr_to_address(ref device as ref unknown) == 0x0 {
        print_error($"no GPU device: {SDL_GetError()}\n")
        return
    }
    print_line($"driver: {SDL_GetGPUDeviceDriver(ref device)}")

    window: ref SDL_Window = ref SDL_CreateWindow(CString.literal("First light\x00"), 1536, 864, SDL_WindowFlags.ZERO)
    if not SDL_ClaimWindowForGPUDevice(ref device, ref window) {
        print_error($"no window for this device: {SDL_GetError()}\n")
        return
    }

    // `SDL_Event` is a `tagless either`, a C union: build it from any member.
    event: SDL_Event = SDL_Event.common(SDL_CommonEvent { type = 0, reserved = 0, timestamp = 0 })
    start: Uint64 = SDL_GetTicks()
    frames: Int = 0
    loop if SDL_GetTicks() - start < 2000 {
        loop if SDL_PollEvent(ref event) {}

        cmd: ref SDL_GPUCommandBuffer = ref SDL_AcquireGPUCommandBuffer(ref device)
        // An array of one is zeroed, which is what C's `= {0}` gives.
        slots: @array(CPointer[SDL_GPUTexture], 1) = @array(CPointer[SDL_GPUTexture], 1) {}
        width: Uint32 = 0
        height: Uint32 = 0
        if SDL_WaitAndAcquireGPUSwapchainTexture(ref cmd, ref window, ref @array_at(ref slots, 0x0), ref width, ref height) {
            swapchain: ref SDL_GPUTexture = ref @array_at(ref slots, 0x0).address
            if @ptr_to_address(ref swapchain as ref unknown) != 0x0 {
                targets: @array(SDL_GPUColorTargetInfo, 1) = @array(SDL_GPUColorTargetInfo, 1) {}
                target: ref SDL_GPUColorTargetInfo = ref @array_at(ref targets, 0x0)
                target.texture = ref swapchain
                target.clear_color = SDL_FColor { r = 0.35, g = 0.20, b = 0.55, a = 1.0 }
                target.load_op = SDL_GPU_LOADOP_CLEAR
                target.store_op = SDL_GPU_STOREOP_STORE
                SDL_EndGPURenderPass(ref SDL_BeginGPURenderPass(ref cmd, ref target, 1, @address_to_ptr(0x0) as ref SDL_GPUDepthStencilTargetInfo))
            }
        }
        SDL_SubmitGPUCommandBuffer(ref cmd)
        frames += 1
    }
    print_line($"{frames} frames")

    SDL_ReleaseWindowFromGPUDevice(ref device, ref window)
    SDL_DestroyWindow(ref window)
    SDL_DestroyGPUDevice(ref device)
    SDL_Quit()
}
```

Build it and run it:

```bash
lilac build
```

```bash
cp SDL3.dll build/debug/ && build/debug/engine
```

You should see a purple window for two seconds and two lines of output. The
first names the driver, which should be `vulkan` on Windows. If
`SDL_CreateGPUDeviceWithProperties` fails, SDL's error says why, and it is
nearly always an out-of-date graphics driver.

## How the code is arranged

In Lilac a folder is one namespace, and the files in it merge. The engine
uses that directly. Each layer below is a folder, and each layer only uses
those above it in this list:

| Folder | What it holds |
| --- | --- |
| `src/Gpu` | Vectors, and thin typed wrappers over SDL_GPU |
| `src/Shaders` | Slang compilation, reflection, the `Program` object, hot reload, cooked shaders |
| `src/Curves` | The curve book, skinning, SVG import |
| `src/Render` | The frame: one file per pass, plus the objects that hold them together |
| `src/World` | Chunks, background loading, procedural clutter |
| `src/Audio` | SDL_mixer voices, filtered by the same distance field as the light |
| `src/Engine` | The one object a game holds |
| `src/*.lilac` | The game: for this guide, a test scene and two demos |
| `shaders/` | Slang source |

A game composes these. The game calls the engine and the engine never calls
the game, so the only way code flows upward is through two small interfaces
you will meet later: a type is a *pass* by having a `run`, and a type is a
*chunk source* by having a `load`.

## How the guide's code stays honest

Every code block that starts with a `// file:` line is a piece of a real
file. Taken in order across the chapters, those pieces are the whole engine:
every line of it, with nothing left for you to fill in. The script
[`extract.py`](extract.py) writes them out:

```bash
python docs/graphics-engine/extract.py examples/engine
```

Give it a chapter number as a second argument to stop at the end of that
chapter. The guide was checked this way: the project as of the end of every
chapter passes `lilac check`, and the finished one builds, passes its tests
and renders the pictures shown here.

The blocks without a `// file:` line are illustrations and are not part of
the project.

So you can read this guide two ways. You can type it in, chapter by chapter,
compiling as you go. Or you can extract it, run it, and use the chapters to
understand what you are looking at. The second way is faster, and the first
is how you end up able to change it.
