# GPU smoke program

Run by hand after changing `libraries/SDL/GPU` or `libraries/Slang`. It
compiles `shaders/smoke.slang` with the Slang wrappers (three entry points
found by their `[shader]` attributes), makes one of every `SDL.GPU`
object, runs a compute pass that doubles 64 floats, renders a tinted
texture, blits it, downloads both results and checks them:

```
compiled 3 entry points; 4 parameters
driver: vulkan
compute: 64 values doubled
render and blit: first texel 64, 127, 191, 255
smoke test passed
```

A failure panics saying what failed.

## Building

Windows x86-64, with `SDL3.dll` (3.2 or later) in `../sdl3` and a Slang
release's `slang.lib` and DLLs set up for `../slang` (see their READMEs).
From this folder:

```bash
llvm-dlltool -m i386:x86-64 -d SDL3.def -l SDL3.lib
```

```bash
lilac build
```

```bash
cp ../sdl3/SDL3.dll ../slang/build/debug/*.dll build/debug/
```

```bash
build/debug/gpu_smoke
```

`SDL3.def` lists every SDL function the wrappers and the program call;
add a line for each new one (or regenerate it from the `C.SDL_…(` calls
in `libraries/SDL`).
