# 6. Normals you can direct

A flat-shaded outline looks like a sticker. To make light wrap around a shape
you need a normal per pixel, and painting normal maps by hand for every piece of
art is exactly the work a curve-based engine should avoid. Instead, **derive the
normals from the outline**, with controls that let you decide how they look.

Think of the outline as the boundary of a height field. Inside, the surface rises
as you move away from the edge. The *profile* says how: rounding like a pebble,
sloping straight like a chiselled stone, or flat with a narrow rim. Then add
noise for surface texture. The normal is whatever that height field implies.

```text
    Round          Chisel         Bevel         Ridge
     ____            /\           ____           /\/\
   /      \         /  \         /    \         /    \
  |        |       /    \       |      |       /      \
```

Everything an artist controls is in `NormalStyle`, which you saw in the last
chapter:

| Field | Meaning |
| --- | --- |
| `profile` | The cross-section: `Round`, `Chisel`, `Bevel`, `Ridge` |
| `radius` | How far in from the edge the profile reaches, in local units |
| `strength` | How steep it is |
| `noise_scale` | Features of detail per local unit |
| `noise_strength` | How much that detail tilts the normal |

The test scene's recipes make a good starting point:

| Surface | Profile | radius | strength | noise_scale | noise_strength |
| --- | --- | --- | --- | --- | --- |
| Rough ground | Round | 10 | 0.9 | 0.09 | 1.6 |
| Soft far hills | Round | 14 | 0.5 | 0.05 | 0.5 |
| Stone blocks | Bevel | 6 | 0.8 | 0.12 | 0.8 |
| Polished | Round | 4 | 1.0 | - | 0 |
| A bush's clump | Round | 26 | 1.1 | 0.22 | 1.0 |

## Baking

The normal is a function of the outline, and the outline never changes, even when
a character bends (next chapter). So it only has to be computed once. Each shape
gets a rectangle of a shared `RGBA8` atlas, and one compute dispatch fills it:

| Channel | Holds |
| --- | --- |
| R, G | The normal's x and y, mapped to 0..1. Z is rebuilt, since it's always positive |
| B | The distance in from the edge, over a 16-unit range |
| A | 1 |

The blue channel is a bonus: the distance is computed anyway, and the ink
outlines of the painted style read it.

The first part of the shader is the same crossing test as before, because the
bake needs to know whether it's inside, plus a closed-form closest point on a
quadratic. That function is Inigo Quilez's, and it's worth being aware it solves a
cubic. It's far too slow for a per-frame, per-pixel job, and exactly right for a
one-time bake.

<<< shaders/BakeNormals.slang#params >>>

A profile is a function from the distance to the *slope* of the height. Slope is
what's needed for a normal, so there's no need to differentiate anything
numerically.

<<< shaders/BakeNormals.slang#profile >>>

The `Round` line deserves its maths spelled out. A quarter circle of height over
normalized distance t is `h(t) = sqrt(1 - (1-t)²)`, whose derivative is
`(1-t) / sqrt(1 - (1-t)²)`. That goes to infinity at the very edge, which is the
true shape, but a normal pointing fully sideways just looks like a dark rim. So
the denominator is clamped at 0.15.

To add your own profile, add a variant to `Profile` in Lilac and a branch here.
`@tag` passes the variant's number to the shader, so the two can't drift as long
as you add both at the end.

The main loop finds the nearest curve point, works out whether the texel is
inside, and builds the gradient.

<<< shaders/BakeNormals.slang#main >>>

The height rises going inward, so the gradient points along `inward`, and the
surface normal tilts the opposite way: `n = normalize(-gradient, 1)`. The noise is
a central difference of three octaves of value noise, added directly to the
gradient. The texels just outside the outline are filled too (with the direction
flipped), because a linear filter at the shape's edge will read them.

The cost is O(curves) per texel, which is fine at load. It does show up when
streaming, where each chunk upload bakes its terrain, and that's most of the
1.8 ms per upload measured in chapter 18 on an integrated GPU.

## How to get it wrong

**The radius is too big for the shape.** The distance field has a crease along the
medial axis, the line of points equally far from two edges. On a thin shape with
a large `Round` radius, the normals flip across that line and you get a visible
ridge down the middle. Sometimes that's desirable (a leaf's vein), and otherwise
keep the radius below half the thickness.

**The noise is too fine.** At 384×216 a feature smaller than about 2 pixels
just becomes shimmer when the object moves. A `noise_scale` of 0.05 to 0.3
features per local unit is the useful range at a local unit of 1 pixel.

**Normals are too strong.** Strong normals feel "embossed", like an old Photoshop
filter. Keep `strength` at about 1 or lower, unless the surface really is that
bumpy, and let the shading do its work with fewer stronger features.

The Lilac side of the bake, which fills in these parameters for each `BakeJob`, is
with the scene's buffers in chapter 8.
