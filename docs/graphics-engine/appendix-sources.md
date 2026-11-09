# Appendix: sources and credit

## A credit to copy

The curve-rendering code in `shaders/curves_common.slang` follows Eric Lengyel's Slug
reference shaders, which are permissively licensed (see the repository for the exact
terms). The reference README asks for credit in software that uses them. Something like
this will do in your game's credits or about screen:

> Curve rendering based on the Slug algorithm by Eric Lengyel.

The US patent on Slug (10,373,352) was dedicated to the public domain effective March
17, 2026.

## Curves

- Eric Lengyel, "A Decade of Slug": <https://terathon.com/blog/decade-slug.html>
- The Slug reference shaders: <https://github.com/EricLengyel/Slug>
- A walk through the same history: <https://mathewsachin.github.io/blog/2026/03/18/decade-of-slug.html>
- Hackaday's coverage: <https://hackaday.com/tag/slug-algorithm>
- Discussion: <https://hn.nuxt.dev/item/47416736>

## Radiance cascades

- Christopher M. J. Osborne and Alexander Sannikov, *Radiance Cascades: A Novel
  High-Resolution Formal Solution for Multidimensional Non-LTE Radiative Transfer*, the
  method's theory, written for astrophysics: <https://arxiv.org/abs/2408.14425> and
  <https://arxiv.org/html/2408.14425v1>
- Rouli Freeman, Alexander Sannikov and Adrian Margel, *Holographic Radiance Cascades
  for 2D Global Illumination*: <https://arxiv.org/abs/2505.02041>
- Jason McGhee's explanation, with code: <https://jason.today/rc>
- An implementation: <https://gh.r-mj.com/entropylost/amida>

## Procedural placement

- Reporting on GTA 6's procedural objects: <https://80.lv/articles/gta-6-engine-will-reportedly-feature-procedural-object-generation>
- The clutter system in s&box: <https://sbox.game/dev/doc/systems/clutter>
- An I/ITSEC 2016 paper on procedural placement: <https://xcdacademy.s3.amazonaws.com/iitsec/2016/2016_16025.pdf>
- GPU placement: <https://medium.com/@kacper.szwajka842/gpu-run-time-procedural-placement-on-terrain-cc874e39bbfb>

## SDL_GPU and shaders

- `SDL_CreateGPUShader`, which documents the descriptor sets: <https://wiki.libsdl.org/SDL3/SDL_CreateGPUShader>
- A forum thread on what determines the set for uniforms: <https://discourse.libsdl.org/t/sdl-gpu-what-determines-the-set-for-uniforms/55536>
- SDL_shadercross, for comparison: <https://deepwiki.com/libsdl-org/SDL_shadercross/3-core-library>

## Formulas named in the text

These are well known and were written from memory of the published methods:

- Quadratic Bézier distance and soft shadows: Inigo Quilez.
- Quadratic approximation of a cubic: the standard midpoint error bound.
- Jump flooding: Rong and Tan.
- Cloud noise, Beer-powder: Andrew Schneider, *The Real-Time Volumetric Cloudscapes of
  Horizon: Zero Dawn*.
- Bloom chain: Jorge Jimenez, *Next Generation Post Processing in Call of Duty: Advanced
  Warfare*.
- Tone curve: Krzysztof Narkowicz's fit of ACES.
- Interleaved gradient noise: Jorge Jimenez.
- Reflectance: Christophe Schlick's approximation.
