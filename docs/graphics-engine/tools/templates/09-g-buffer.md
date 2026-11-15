# 9. The G-buffer

A deferred renderer is the right architecture here, for the reason you'd guess.
Radiance cascades, fog and water all need to know what's at each pixel, and they
all want to run once per pixel regardless of how many sprites overlapped there.
So the first pass doesn't compute any light. It only records what's visible,
into a set of textures everything later reads.

| Target | Format | Holds |
| --- | --- | --- |
| `albedo` | RGBA8 | Colour; alpha is 1 where something was drawn |
| `normal` | RG16F | The normal's x and y; z is rebuilt, always towards the camera |
| `light` | RGBA16F | Emission in rgb, the pixel's world z in alpha |
| `surface` | RGBA8 | Material index, ink outline, unused, occluder flag |

Four targets is exactly SDL_GPU's limit. All four formats are guaranteed
colour-target formats on every driver, which is more important than having the
ideal size for each.

The whole scene is one instanced draw: 6 vertices per instance, no vertex buffer,
with the instance data fetched from a storage buffer. The depth test sorts the
overlapping sprites. There's no blending, and everything in the G-buffer is opaque.
Light passing through things (fog, water, leaf translucency) is handled by later
passes as volumes or by material rules. If you need true alpha-blended glass, it
goes in a small forward pass after shading, which this guide doesn't build.

## Shared shader code

<<< shaders/material.slang >>>

<<< shaders/sprite_vertex.slang >>>

The bit trick in `corner_of` is two triangles packed into two constants: for
vertex numbers 0 to 5, `0x1A` and `0x34` give the x and y of each corner. They
produce `(0,0) (1,0) (0,1) (1,0) (1,1) (0,1)`.

`pinhole` is the whole camera. Chapter 13 is about what that gives you, but read
it now and notice how little it is. The x and y scale one world unit to one final
pixel at z = 0, and `w = (D+z)/D` does the rest. Because `w` differs across a
sloped quad, the rasterizer's perspective-correct interpolation of `local` means
the curves on it come out correctly foreshortened, with no extra code.

## The vertex and fragment shaders

The fragment code is shared by every shader that draws into the G-buffer, so
it is a module. It discards what's outside the outline, then fills the
targets. `__exported import` passes its own imports on, so a shader that
imports it has the curves and the vertex helpers too.

<<< shaders/gbuffer_fragment.slang >>>

The sprite shader is both stages in one file. The vertex entry point expands
each instance to a quad covering its shape's bounds; the fragment entry
point is one call. Its `params` are read by the vertex stage only, and the
curves and the normal atlas by the fragment stage only, and chapter 3's slot
plan binds each where its stage looks.

<<< shaders/Sprite.slang >>>

The skinned characters of chapter 7 are drawn the same way: a vertex entry
point that skins, and the same fragment code.

<<< shaders/Skinned.slang >>>

The normal is assembled in the instance's own frame. The baked normal says which
way the surface leans in the shape's local space, and the tangent and bitangent say
where local x and y went in the world. For a flat sprite they're the rotation and
scale. For a facet, they carry the slope, which is how a wall's side gets a normal
that faces sideways.

`front` is negated because z grows away from the camera. It's easy to get this
sign wrong, and the symptom is a surface lit from behind.

The `outline` channel comes from the bake's distance to the edge: if this pixel is
closer to the edge than the material's outline width, in final pixels, mark it.
The conversion needs `pixels_per_unit`, because a sprite scaled up should have the
same line width as one that's not.

## The pass

<<< src/Waffle/Render/gbuffer.lilac#uses,pass >>>

This pass is your first full example of the shape every pass takes: `new` creates
programs and targets through `Tools`, `run` sets what the shaders need, draws, and
publishes.

Two remarks. Both draws go to the same `DrawTargets`, so the frame records them
in one render pass, which clears the targets first because they have not been
drawn to yet this frame. And depth uses `Depth32Float` if the device has it,
falling back to `Depth24Unorm`, as not every GPU supports both (`Tools.depth`).

## How many samples?

`Tools.scale` sets the G-buffer's size relative to the final picture. It's the
choice between two looks, and it isn't really about quality:

| Scale | G-buffer | Edges | Cost on an integrated GPU |
| --- | --- | --- | --- |
| 2 | 772×436 | Smooth: four samples per final pixel, resolved after shading | 0.72 ms |
| 1 | 386×218 | Crisp: every edge on the pixel grid | 0.28 ms |

The realistic style wants 2. The painted style in chapter 16 wants 1, since hand-
placed pixels don't have grey edges.

On the RTX 4070 SUPER this pass takes 0.04 ms at scale 2. An earlier measurement
with 600 sprites gave 0.06 ms there and 1.19 ms on the integrated GPU. Fill rate
and curves per band are what matter, more than instance count. Keep bands
reasonably full: a shape with many curves in few bands makes every one of its
pixels loop over all of them.
