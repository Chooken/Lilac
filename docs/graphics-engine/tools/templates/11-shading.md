# 11. Shading: edges, sun and light through leaves

Here's where all the previous work turns into colour. For every G-buffer pixel, the
shade pass finds where it is in the world, what light reaches it, and how its
material responds. It's one compute shader, and this chapter goes through it.

## Finding the pixel in the world

The G-buffer stored each pixel's z. The camera is the pinhole of chapter 9, so going
from the screen back to the world is one multiplication:

```text
screen = pixel centre / scale - half_view
w      = (D + z) / D
world  = camera + screen * w
```

Then `here = world - domain_origin` is the position in the light field. Layers far
from z = 0 are outside what the light field knows, since it only solves the plane
of the game, so the `gi` value fades cascades to flat ambient light between
`gi_near` and `gi_far`.

## Edge lighting

Look at any richly lit 2D game. The ground isn't uniformly lit. It has a bright rim
where it meets the air, fading to dark a few pixels in. That's what makes terrain
read as a solid mass, and it's one of the things that makes Terraria-style
pictures look the way they do.

There's a physically motivated way to get it. A solid texel gets no light from the
field at its own position, as rays can't get inside. So ask instead: where's the
nearest air? That's the first jump flood's output. Read the light there, a little
way out from the surface, and then fade it by how far inside you are:

```slang
float2 nearest = air.Load(int3(int2(floor(here)), 0)).xy;
float2 out_of_it = nearest - here;
float d = length(out_of_it);
lookup = nearest + (d > 1e-3 ? out_of_it / d : float2(0, 0)) * 1.5;
fade = exp(-d / params.edge_depth.rgb);
```

`edge_depth` is per channel, (6, 4, 3) pixels by default. Red light penetrates
further than blue, just as it does in skin and wax. **The same two lines are both
the edge light and the subsurface scattering of solid matter.** A torch next to a
rock lights the rock's near edge warm, and the warmth bleeds inward in a way no
normal map would give you.

The lookup starts 1.5 pixels into the air because the very first air texel sits
partly inside the occluder's rasterization, and its light is unreliable.

There's one artifact to know about. On a thin solid, two sides are equally near, and
the nearest-air direction flips along the middle. You'll see a crease along the
medial axis of a thin wall, and it's the same phenomenon as in the normal bake. For
material meant to be thin, set `edge` to 0, which makes it read the field where it
stands.

## Sun and water on the way

The sun's visibility was computed for every air texel in the light field pass.
Solid pixels read it at their lookup position, which is the same thing that makes
the sun appear to wash over edges.

If the pixel is below the water, the sunlight has travelled through water to reach
it. Beer-Lambert again, with the distance being the depth divided by how steep the
sun is: `exp(-extinction * depth / max(-sun.y, 0.1))`.

## Light through thin things

The other half of subsurface scattering is light passing through thin material:
leaves glow when they're backlit, and fabric and ears do too. A material's
`translucency` handles this with the same gather function, with the normal's xy
flipped, as though it were looking through to the other side:

```slang
float3 back = gather_at(lookup, float3(-n.xy, n.z), params.elevation, params.probes, params.spacing);
behind = lerp(params.ambient.rgb, back, gi) * material.translucency * base.rgb;
```

It's cheap and the right shape. A grass blade with the sun behind it lights up,
exactly when it should.

## Style

The last section of the shader decides whether the light comes smoothly or in steps.
Chapter 16 is about this. It's written here for the code to be in one place.

## The shader

<<< shaders/Shade.slang#params >>>

<<< shaders/Shade.slang#main >>>

<<< shaders/Shade.slang#style >>>

## Resolving

If the G-buffer is at twice the final size, the four shaded samples have to become
one pixel. This is where the anti-aliasing from chapter 5 actually happens, by
averaging *shaded colour*.

Pixels with no surface let the sky show through by that fraction, so a soft edge
against the sky is a real blend.

<<< shaders/Resolve.slang >>>

The alpha channel of this output carries one depth for the fog and water. There's a
subtle bug waiting there. A pixel on a silhouette, half tree and half far sky, has
two depths. If it used the nearest, the blended pixel would be treated as being in
front of the water it's actually behind, and a bright line appears around everything
standing in water. Keeping the *farthest* drawn z makes a silhouette's edge pixel
behave as what's behind it.

## The pass

<<< src/Waffle/Render/shade.lilac#uses,settings,pass >>>

Notice how the pass declares what it needs by name, without knowing who made them:
`albedo`, `normal`, `light`, `surface`, `sun`, `air` and `cascade0` are all just
names on the board.

Costs are small: 0.02 ms on the RTX, 0.49 ms on the integrated GPU at scale 2, 0.20
ms at scale 1. It looks up five textures and walks four directions per pixel, once.
That's the benefit of deferred shading.

## Things that will go wrong

**Surfaces look lit from behind.** The normal's z sign in the G-buffer doesn't match
the convention here. Normals face the camera, so z is positive after rebuilding.

**A bright halo on every edge against the sky.** Your lookup is reading outside the
domain, or your `surface.a` flag isn't set. Debug by showing `fade` as the colour.

**Water-covered ground looks too bright.** The in-slab test failed for that pixel,
so the sun wasn't attenuated.

**Everything is dark at first, then brightens.** That's the bounce building up over
frames, and it's normal for the first dozen frames after a cut.
