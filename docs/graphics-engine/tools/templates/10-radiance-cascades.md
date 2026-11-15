# 10. Radiance cascades

This is the chapter the rest of the engine exists for. Radiance cascades give you
real-time global illumination with no noise, no denoiser and a cost that doesn't
depend on how many lights there are. A torch, a thousand glowing mushrooms and the
sky all cost the same. They're also a remarkably good fit here, because the method
is at its best in 2D, and at 384×216 a modest GPU can afford a generous version.

## The idea

To light a point correctly you'd shoot rays in many directions and see what they
hit. Doing that per pixel is hopeless. Alexander Sannikov's insight is about what
detail you actually need:

- **Near a light or an edge**, what you see changes quickly with *position* and
  slowly with *direction*, since only a few directions matter and they're wide.
- **Far from it**, what you see changes slowly with position but quickly with
  direction, since a small far-away light only covers a sliver of your view.

Shadows in the real world obey this: a penumbra is sharp close to the caster and
blurry far away. So instead of one grid with many rays per probe, build a stack
of grids. The bottom level has many probes shooting a few short rays, and every
level above has a quarter as many probes in 2D, shooting four times as many rays,
each a chunk further out.

| Cascade | Probe spacing | Directions | Interval (pixels) |
| --- | --- | --- | --- |
| 0 | 2 | 4 | 0 to 2 |
| 1 | 4 | 16 | 2 to 10 |
| 2 | 8 | 64 | 10 to 42 |
| 3 | 16 | 256 | 42 to 170 |
| 4 | 32 | 1024 | 170 to 682 |

Each level's rays start exactly where the previous level's end:
`start(i) = 2(4^i - 1)/3` and `end(i) = start(i+1)`. Five levels reach 682 pixels,
which spans the 512×320 domain's diagonal. Since each level has half as many
probes per axis but four times the directions, **every cascade has the same number
of texels**. So the memory is fixed, 5 × 512×320 × 8 bytes = 6.5 MB, and so is
the cost per level.

Then you compute from the top down. Each level traces its short rays. A ray that
reaches its end without hitting anything picks up what the level above saw from
there, in that direction. By the time you reach cascade 0, each of its probes knows
the light arriving along its four directions, from the entire scene.

## Laying out a cascade

Each cascade is one texture, divided into a grid of tiles, one tile per direction.
Inside a tile, one texel per probe. This is the direction-first layout, and it means
a texture filter inside a tile interpolates between neighbouring probes in the same
direction, which is exactly what reading the light field needs.

```text
cascade 0: 2×2 tiles (4 directions), each tile 256×160 probes
cascade 1: 4×4 tiles (16 directions), each tile 128×80 probes
cascade 4: 32×32 tiles (1024 directions), each tile 16×10 probes
```

The merge has a pleasant simplicity. A direction `d` of level `i` covers four
directions of level `i+1`, numbered `d*4 + c` for `c` of 0 to 3. Its upper
radiance is their mean.

## The world as light sees it

Before tracing rays, the pass needs something to trace against. It draws the
occluders, the first `occluder_count` instances, into two domain-sized textures:
their emission (with alpha marking "solid") and their colour.

The domain is flat. All the gameplay happens at z = 0, and the light lives in that
plane. This is the central simplification of the 2.5D approach: backgrounds and
foregrounds parallax for the camera, but light is solved once in the plane where
the game is played.

<<< shaders/occluder_fragment.slang >>>

<<< shaders/Occluder.slang >>>

The characters block light too, with the same skinning as in the G-buffer:

<<< shaders/SkinnedOccluder.slang >>>

## Distance fields by jump flooding

Rays march much faster through a signed distance field, because at each step you
can safely move by the distance to the nearest solid. To build one per frame, use
**jump flooding**. Each texel stores the position of the nearest seed found so far.
Then, for step sizes 256, 128, ..., 1, each texel looks at eight neighbours that
far away and keeps the closest seed any of them knows about. It's nine lookups per
texel for each of ten passes, regardless of the scene. The tenth is an extra pass
with step 1 at the end (known as JFA+1), which repairs most of the small errors the
method leaves.

It runs twice, on two different questions:

- From the **air** texels: for each solid texel, where's the nearest air? This
  gives bounced light a place to read from, and chapter 11 uses it for edge
  lighting.
- From the **solid** texels: for each air texel, how far's the nearest solid? That
  distance is the SDF.

<<< shaders/JfaSeed.slang >>>

<<< shaders/JfaStep.slang >>>

<<< shaders/JfaResolve.slang >>>

## What rays hit

A ray that hits a solid should see that solid's light. It emits what it emits, plus
the light falling on it, bounced off by its colour. That light falling on it comes
from *last frame's* cascade 0, which makes the bounce recursive through time: each
frame adds one more bounce, and the picture converges within a few frames.

The texel's own position is inside a solid, where the field is dark, so it reads
from its nearest air, which is what the first flood was for.

<<< shaders/SceneLight.slang >>>

The shared functions for reading cascade 0 are used in several places.

<<< shaders/rc.slang >>>

`gather_at` is worth a closer look. The light field is 2D, with rays in the plane,
but a surface's normal can point at the viewer, where no ray travels. So it treats
each of the four directions as lifted out of the plane by an `elevation` angle, as
if the light came from slightly in front. It's a fiction that gives good results.
A normal facing the camera sees all four directions equally, the `0.25 / se`
normalization gives it exactly the mean, and a normal facing left sees more of the
left-hand light. The test scene uses an elevation of 0.6 radians.

## The cascade shader

<<< shaders/Cascade.slang#params >>>

Rays crossing the water should be tinted by it, which is what makes the light change
as it goes below the surface. That could be a ray march, but the water is a
rectangle, so the length of a segment inside it has a closed form:

<<< shaders/Cascade.slang#water >>>

Then the trace itself. It marches the distance field, and if the ray gets within a
pixel of something solid, looks at whether that texel really is solid. Rays carry
two results: the radiance they hit, and how much of anything beyond them survives
the water they crossed.

<<< shaders/Cascade.slang#trace >>>

<<< shaders/Cascade.slang#merge >>>

And the main function. The top level is simple: trace, and anything that gets out
sees the sky. `sky * max(0, -dir.y * 0.8 + 0.2)` makes light come mostly from
above (y points down), with a little from everywhere.

<<< shaders/Cascade.slang#main >>>

## The bilinear fix

A level has twice the probe spacing of the one below, so a lower probe sits between
four upper ones. The original method traces its ray to the end of the interval, then
bilinearly samples the upper level there.

The problem is that the sample can come from an upper probe on the other side of a
wall, and light leaks through it. Thin walls glow. The fix, developed by the
radiance cascades community, is to trace **one ray to each of the four upper
probes**, to the exact start of the upper interval for that probe. Now if a wall
separates you from one of them, that ray is blocked and its contribution is zero.
Light stops leaking.

It costs four times as many rays and is worth it. Here's what it does on a real
frame (RTX 4070 SUPER / integrated GPU, one jump flood and the five cascades):

| Probe spacing | Fix on | Fix off |
| --- | --- | --- |
| 1 | 0.52 ms / 17.9 ms | 0.26 ms / 8.6 ms |
| 2 (the default) | 0.23 ms / 7.5 ms | 0.13 ms / 3.7 ms |

The default, spacing 2 with the fix, gives up some sharpness at the very smallest
scale, which at this resolution you can't see, and keeps the leak-free result.

## The sun

The sun is infinitely far away and very bright, the worst case for a method based
on intervals, and cheap to do separately. For each air texel, march the SDF towards
the sun, keeping the smallest `softness * d / t` seen along the way. That is Inigo
Quilez's soft-shadow estimate: passing close to something (small `d`) far from the
shaded point (large `t`) gives a penumbra.

<<< shaders/Sun.slang >>>

## The pass

<<< src/Waffle/Render/light_field.lilac#uses,settings,pass >>>

Cascades are created with `COLOR_TARGET` usage as well as storage, solely so that
cascade 0 can be cleared in a render pass at startup. It's read one frame before
it's first written, and SDL's textures don't start zeroed.

<<< src/Waffle/Render/light_field.lilac#new >>>

The order in `run` carries meaning: the occluders first, then the nearest-air flood,
then what surfaces look like to rays, then the SDF, then the cascades, then the sun.

<<< src/Waffle/Render/light_field.lilac#run >>>

<<< src/Waffle/Render/light_field.lilac#occluders >>>

<<< src/Waffle/Render/light_field.lilac#flood >>>

The interval numbers from the table above come straight out of this loop. Since
`pow2(2 * level)` is `4^level`, the `interval_start` is the formula from the top
of the chapter.

<<< src/Waffle/Render/light_field.lilac#cascades >>>

## What it costs, and how to pay less

On the integrated GPU this pass is by far the most expensive in the frame:

| Pass | RTX 4070 SUPER | AMD integrated |
| --- | --- | --- |
| Light field | 0.31 ms | 9.91 ms |
| Everything else together | 0.15 ms | about 3.4 ms |

The cost is rays × steps. You have several knobs, and I've measured only the
last two:

1. **Update the upper cascades less often.** Distant light changes slowly, so
   levels 3 and 4 could run on alternate frames.
2. **Shorten the march.** 32 steps is generous for a good SDF. Try 16.
3. **Shrink the domain.** 512×320 is about 1.3 to 1.5 times the view. Each 10% you
   trim from both axes saves 19% of the pixels.
4. **Widen the spacing.** Going from 1 to 2 more than halved the cost, as in the
   table above. Softer contact shadows are the price.
5. **Drop the bilinear fix** on your lowest setting. It halves the cascades, and
   thin walls leak a little.

The Steam Deck, which is the performance target this guide assumes, should land near
2.5 ms for the floods and cascades. That's an estimate from it having roughly three
times the compute of this integrated GPU, and it hasn't been measured.

There's a newer variant, Holographic Radiance Cascades, which removes the remaining
artifacts by construction. Its paper is worth reading, but at this resolution the
artifacts it removes are below what you can see, and the plain method with the
bilinear fix is simpler.

## What will go wrong

**Light crawls when the camera moves.** The domain must move in steps of the top
cascade's spacing, 32 pixels here, so that every probe of every level sits at the
same world position before and after. That's `View.domain_origin`.

**Banding in soft shadows, like rings around a light.** The classic radiance cascades
artifact, caused by the discontinuity between one interval and the next. A smaller
spacing reduces it, and the bilinear fix hides much of it.

**Walls leak.** First check that the bilinear fix is on. If it is, the wall is thinner
than the ray's step: the `d < 1.0` check catches any solid a ray passes within one
texel of, so anything 1 pixel thick or more is fine.

**Light takes a few frames to settle.** That's the recursion through time. In a
game you'll never notice. When capturing a screenshot, run the frame a couple of dozen
times first, as `Demo.capture` does.
