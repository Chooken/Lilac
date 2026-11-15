# Engine spikes

Spikes S1 to S7 of [the engine plan](../engine-plan.md): a program that
compiles each shader in `shaders/` with no entry point named, once for
SPIR-V and once for Metal, and prints what Slang gives back (parameters,
attributes, entry points, each stage's code, dependencies). The results
are in the plan's "Spike results".

Run it again after upgrading Slang:

```bash
lilac build
```

Copy `slang*.dll` from `examples/slang/build/debug` into `build/debug`,
then run `build/debug/spikes.exe` from this folder.

- `engine.slang` declares the engine's attributes, as the plan's
  `shaders/engine.slang` will.
- `Fog.slang` is a compute shader with every resource class, an unused
  texture and a read-only `RWTexture2D` (S6).
- `Sprite.slang` is a vertex and a fragment shader in one file, with
  resources used by one stage, by the other and by both.
- `EntryUniform.slang` has an entry-point `uniform` parameter (S7).
