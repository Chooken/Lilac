# 12. Sky, clouds and fog

Three passes make the air. The sky is a gradient, the clouds are a real volume
marched per pixel, and the fog is a thin volume between the camera and whatever it
sees, lit by the same light field as everything else.

## The sky

A gradient and a sun disc. Nothing else is needed, because clouds and hills will
hide most of it. This is also the shortest example of a complete pass.

<<< shaders/Sky.slang >>>

<<< src/Waffle/Render/sky.lilac#uses,pass >>>

The sun appears as a disc *in front of* the camera whichever direction it's lighting
surfaces from. The real light direction has a z pointing at the camera, because
surfaces need to be lit from the front to be visible, which means the sun is behind
the viewer, where it couldn't appear on screen. A convincing picture matters more
than consistency here.

## Volumetric clouds

Volumetric clouds are usually the most expensive thing in a 3D game. Here, they're
one of the cheapest passes, for a reason specific to this kind of engine. The screen
has only about 84,000 pixels, and the clouds live in a shallow slab far behind the world.

Consider what a pixel looks through. In the pinhole camera a point on the view ray
at parameter t is

```text
p(t) = (camera + s * t, D * (t - 1))
```

where `s` is the pixel's offset from the screen's centre, and z = 0 is `t = 1`. The
deck is the slab of z between 2200 and 2900, so t runs from `(D+2200)/D` to
`(D+2900)/D`. The march is short and always the same length, so 28 steps suffice.
Because the volume sits in world space, it parallaxes correctly and moves past as the
camera does, at about a fifth of the speed.

The noise is a tiling 128³ texture, baked once at startup. Value noise makes the
soft, large shapes and inverted Worley noise carves them into billows, which is
the standard approach from Andrew Schneider's Horizon clouds. A second channel holds
finer detail that erodes the edges.

<<< shaders/CloudNoise.slang >>>

Then the march. At each step, take the density, then a second short march towards
the sun to see how much light gets here:

<<< shaders/Clouds.slang#params >>>

<<< shaders/Clouds.slang#main >>>

Three lines hold most of the look:

- `exp(-tau)` is Beer's law, how much sunlight survives to this point.
- `(1 - exp(-tau*2 - 0.2))` is the powder term. A real cloud's edges are darker than
  its interior when you look towards the sun, because a droplet there scatters
  light that has barely been scattered at all towards you. This one term is the
  difference between clouds and smoke.
- `phase` mixes a forward-scattering Henyey-Greenstein lobe with a backward one, so
  clouds light up near the sun without going dark away from it.

## Posterized clouds

A smooth volume is out of place in a painted picture, but the volume is still useful,
since it gives you real clouds with real light direction. So quantize it, the same
way the shade pass quantizes surfaces:

<<< shaders/Clouds.slang#paint >>>

`own` is the cloud's colour, with its opacity divided out. Its brightness snaps to
steps in log space, and the step selects a tint, blue-violet in the shadows and warm
in the light. Then the opacity snaps to `layers` steps, which gives the flat
overlapping layers of a matte painting. Both are per-pixel decisions on a smooth
field, and because the field is smooth, the band boundaries are clean curves.

![The clouds in the painted style](images/painted_above.png)

*The same volume, posterized. The band edges are clean curves because the field
underneath them is smooth.*

The parameters come from `Style`: `cloud_bands = 2.5` and `cloud_layers = 3` in the
painted preset, and 0 in the realistic one, which skips this block. Here's the pass:

<<< src/Waffle/Render/clouds.lilac#uses,settings,pass >>>

The pass replaces `background` with the sky behind the clouds. Disable it and
`background` is the bare sky, and the shade pass doesn't know the difference.

On the integrated GPU this costs 1.05 ms, and it's the second most expensive pass in
the frame. If you need to save time, dropping the light steps from 5 to 3 is nearly
invisible, and rendering at half resolution with a bilinear upsample is fine for
something this soft. Avoid that second option for the painted style, as the crisp
band edges are the point.

## Fog and light shafts

A shaft of light is what you see when dust in the air is lit in some places and
shadowed in others. So to get shafts you integrate along the view ray through a
participating medium, and for each point ask how much light gets there. In a 3D
engine that's froxels, a whole 3D grid of light and density. **You don't need them**,
because the sun's visibility and the cascades are already computed in 2D at every
point of the plane, so you can sample them in passing.

For each pixel, 16 slices march from the camera to the surface. Each slice sits at
some z, and the pinhole gives its world position. There, look up three things: how
dense the fog is, the sun's visibility, and the fluence from the cascades.

```text
slice z  ->  world = camera + screen * (D + z) / D
         ->  density: base * wisps * height falloff
         ->  light: ambient + sun * visibility + fluence
```

This uses the GI data directly. Fog next to a torch glows the torch's colour, with
no extra work, and the fog's shafts follow the same occluders as everything else. Because each slice looks up at its own world position, the shafts
parallax with depth like the things around them.

<<< shaders/Fog.slang >>>

![Light shafts](images/above.png)

*The shafts come from a row of beams just above the top of the picture.*

The fog stops at the pixel's z, using the depth `Resolve` stored in the alpha
channel, and it passes that depth along for water.

Inside the water slab it's zero. Water has its own medium, and the water pass handles
it.

<<< src/Waffle/Render/fog.lilac#uses,settings,pass >>>

## Tuning fog

Fog's parameters are touchier than they look, because the sun is several times
brighter than 1. Density is per world pixel, so a value of 0.01 means your scene is
gone within a hundred pixels. In its first working version this pass had a higher
density and scattered all of its light towards the camera, and the picture turned
solid white. The defaults, a density of 0.0009 and a `phase` of 0.3, came out of that.

| Parameter | Lower it if | Raise it if |
| --- | --- | --- |
| `density` | The picture is washed out | Hills have no depth |
| `height_scale` | Fog should pool in valleys | It should fill the sky |
| `phase` | Shafts are too bright | Shafts are invisible |
| `z_end` | Far layers disappear | Far layers are too crisp |

Sixteen slices with no jitter would band badly for a sharp feature, but shafts through
an SDF-softened shadow aren't sharp. Per-pixel jitter isn't a good idea at this
resolution, since the noise reads as texture on a picture this small and there aren't
enough pixels for a denoiser to work with. That's a general lesson of
low-resolution rendering: techniques built around noise and a temporal filter don't
transfer, and it's better to use fewer, smoother samples.

The pass costs 0.74 ms on the integrated GPU.
