# 14. Water

Water combines several effects: a reflection like the one in *Kingdom*, ripples,
tinted depth, light that behaves differently below the surface, and a screen that
can be half above and half below. Usually each would be a separate system with its
own special cases. Here they are one piece of geometry, used a few different ways:
**where does each view ray enter and leave the water?**

A body of water is a slab, an axis-aligned box in the world:

```text
          z_near                     z_far
camera      |                          |
   @ - - - -|~~~~~~~~~~~~~~~~~~~~~~~~~~|  <- level (world y)
            |                          |
            |          water           |
```

## The geometry

Call the camera `(x_c, y_c, -D)`. A pixel at offset `s` from the screen's centre
looks along the ray

```text
P(t) = (camera + s * t,  D * (t - 1))
```

so `t = 1` is z = 0. With `h = level - y_c`, the ray reaches the water's surface
at

```text
t_w = h / s.y
z_w = D * (t_w - 1)
```

and it actually sees the surface if `t_w > 0`, `z_w` is between `z_near` and `z_far`,
and nothing drawn is in front (`t_w < t_hit`).

Now think about which camera positions need special treatment. Above the surface, a
ray pointing down (`s.y > 0`) hits it, and everything below it is seen through water.
Below the surface, a ray pointing up hits it from underneath, and the camera is
looking through water from the start. At the surface, the screen splits at the
horizon. Every one of those falls out of the equations above with no special case,
and that is the answer to the "half underwater, half not" requirement.

![The camera at the surface](images/waterline.png)

*The camera at the surface: the screen splits at the horizon.*

![The camera below the surface](images/below.png)

*The camera below it: the bed is lit through the water, and the surface is a bright
line near the top of the picture.*

## Reflection without screen-space ray marching

General screen-space reflection is expensive, noisy and full of artifacts, because
a ray walks through a depth buffer that doesn't know what's behind things. **A
horizontal mirror in a pinhole camera is a far easier problem.** Look at where a
reflected ray goes.

A reflected ray is the original with its y flipped about the surface. Its height
above the camera at parameter t is `2h - s.y * t`, and its x is unchanged. Since a
point at depth z is drawn at screen row `r = (y - y_c) * D/(D+z)`, write `t = (D+z)/D`
and the reflected ray appears at

```text
row + s.y = 2 * h * D / (D + z)
```

Two things follow, and each makes this much simpler than general SSR:

1. The x doesn't change, so **the reflected ray stays in this pixel's column.**
   It's a 1D search.
2. At any row, the depth of the ray at that row is known exactly.

So the walk is up the column, one row at a time, asking "is what's drawn in this row
as far back as the ray has reached?". It's precise to the pixel with no noise. And with
only a couple of hundred rows to walk, it's fast too.

If nothing is crossed, the ray leaves the world. At infinity it reaches row `-s.y`,
so a mirror of the sky is drawn from the picture itself if the sky's visible there,
and a constant otherwise.

<<< shaders/Water.slang#params >>>

<<< shaders/Water.slang#surface >>>

`ripple` makes the small waves, sums of a few sines, and they're used both to bend
what's seen through the surface and to wobble the reflection sideways. The swell
alone moves the edge of the water, for a reason that you'll see below.

## Seeing through

Between where a ray enters the water and where it hits something, light is absorbed
and scattered. The absorption is exponential, per channel, which is why deep water
turns blue-green: `T = exp(-extinction * path length)`. The path is
`(t1 - t0) * length(s.x, s.y, D)`.

The light *added* by scattering is the other half. Reading it from the cascades is
what lets a light under the water make the water around it glow. There's one important
choice here. The light field only knows the plane z = 0, so `water_light` reads it at
the point where the view ray crosses that plane. If it read deeper along the ray, it
would pick up the distorted position of the banks and lamps, and you'd see ghosts of
them in the water.

<<< shaders/Water.slang#through >>>

Rays in the cascades are also attenuated (chapter 10), so the sun and lamps reach
underwater objects correctly tinted. The light field doesn't depend on the camera at
all, so moving the camera below the surface changes nothing about the light, only
the view of it.

## The reflection walk

<<< shaders/Water.slang#mirror >>>

`scene >= previous - 1 && scene <= z + 1` is the crossing test. The ray's depth was
`previous` at the last row and `z` at this one. If what's drawn here lies in that
range, the ray crossed it.

## Putting it together

<<< shaders/Water.slang#main >>>

The Fresnel term decides how much is reflected. From above, the Schlick approximation
with water's 2% at normal incidence: nearly transparent looking straight down, a
mirror at grazing angles. From below, there's also total internal reflection: past
48.6 degrees from the normal, no light gets through from above, and the underside of
the surface is a perfect mirror of the underwater scene. It's the effect you see
looking up in a swimming pool.

Notice the side test at the top: the pond's left and right banks are decided by where
the ray crosses z = 0. The water is really a slab in depth, but it's bounded in x by
the plane of the game, so the pond has no visible side walls, and it fits exactly
between the two banks you can see.

## The waterline

The slab's front has a top edge, the line where its top surface meets the cut-away
view of its interior. It's one row of the picture, at

```text
s.y = h * D / (D + z_near)
```

Drawing a thin bright line there gives the water a definite edge. It's a small thing
that does a lot for readability.

<<< shaders/Water.slang#line >>>

The line is moved by `swell`, the long waves alone. The first version used the full
`ripple`, whose high frequencies are comparable to a pixel, and the line had notches
in it. It's drawn in front of everything behind the slab's front, so that it runs
unbroken across the pond. `WaterBody.line` sets it: rgb multiplies the light there,
and alpha is the thickness in final pixels, with 0 meaning no line.

## The pass

<<< src/Waffle/Render/water.lilac#uses,pass >>>

It costs 0.03 ms on the RTX and 0.19 ms on the integrated GPU.

## Limits, and what to add

**One body of water per frame.** `Frame` holds one `WaterBody`. For several separate
ponds, choose the one nearest the camera per frame, or extend the shader to a list.
The light field would need the list too.

**Silhouettes in water alias a little at scale 1.** A tree's edge is one row in the
reflection, and the wobble offsets whole pixels. At scale 2 it's softer.

**Splashes aren't simulated.** The waves are analytic sines. For a character jumping in,
a 1D wave simulation fits this design well. Keep an array of heights across the width
of the pond, updated with a spring model:

```text
velocity[i] += (height[i-1] + height[i+1] - 2 * height[i]) * c * c * dt
velocity[i] *= damping
height[i]   += velocity[i] * dt
```

Then upload it each frame as a storage buffer and add it to `swell` and `ripple`. A
few hundred entries is plenty.

**Other shapes.** The pool is a box. A river running down a slope isn't. For that,
you'd need a different surface equation, and most of the simplicity in this chapter
comes from the surface being flat and horizontal.
