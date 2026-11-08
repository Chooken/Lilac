# Slang from Lilac

Compiles a compute shader to SPIR-V through [Slang](https://shader-slang.org)'s
C API, then walks its reflection: each global parameter's category,
binding and space, a constant buffer's fields with their offsets and
sizes, and the entry point's thread group size. Every Slang declaration
comes from the generated bindings in `libraries/Slang` (`using Slang.C`),
mounted by `lilac.toml`.

```
SPIR-V: 1864 bytes, magic 0x7230203
4 parameters:
  material (descriptor slot): binding 0, space 0
    48 bytes of uniforms
    tint: float4 at byte 0, 16 bytes
    emission: float3 at byte 16, 12 bytes
    roughness: float at byte 28, 4 bytes
    flags: uint at byte 32, 4 bytes
  albedo (descriptor slot): binding 1, space 0
  linearSampler (descriptor slot): binding 2, space 0
  output (descriptor slot): binding 3, space 0
entry point main: 8 x 8 x 1 threads
```

## Building

Windows x86-64, from a Slang release (2026.21 or later,
`slang-*-windows-x86_64.zip`): copy `lib/slang.lib` into this folder,
then

```bash
lilac build
cp <release>/bin/*.dll build/debug/
build/debug/slang_demo
```

`slang.dll` loads its companions (`slang-compiler.dll`,
`slang-glslang.dll`, ...) from its own folder. Elsewhere, link
`libslang.so` or `libslang.dylib` instead (`link.args`).

## The C API

Slang's C API is the `sp*` functions: the compile request
(`spCreateCompileRequest`, `spCompile`, `spGetEntryPointCode`) and the
whole reflection interface (`spReflection*`). Its blobs and interfaces
(`ISlangBlob`, `slang::IGlobalSession`, ...) are C++ classes, bound as
opaque structures, so the module and component API they offer is not
reachable from C.
