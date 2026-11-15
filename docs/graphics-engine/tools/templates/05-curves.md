# 5. Curves instead of sprites

A picture of 384×216 has only 82,944 pixels, so why draw it with analytic
curves at all? Not for sharpness. Nobody will see a difference between a
curve and a good bitmap at that size when both sit still.

The reason is that this engine borrows its thinking from 3D rendering, where
you store geometry and derive the picture. An outline gives you, for free:

- A silhouette that stays clean under rotation, scaling and skeletal
  bending, where a bitmap would need redrawing or a rotation filter that
  destroys the look.
- A signed distance to the edge, which the normals (chapter 6), the ink
  outlines (chapter 16) and the light's occlusion (chapter 10) all use.
- A shape that costs kilobytes on disk, so a whole open world streams easily
  (chapter 18).

The cost is honest and you should weigh it now. **Curves shift the hardest
work to your art pipeline.** Bitmaps can be drawn in any paint program, while
this engine needs vector outlines plus a material and detail layer on top.
Chapter 17 imports SVG from Inkscape, which gets you started. For a full game
you'll want better tools, and that, not the renderer, is the biggest risk of
the whole project.

## The Slug method

Eric Lengyel's Slug renders a filled quadratic outline directly in a fragment
shader, with no preprocessing into triangles or distance textures. The patent
was dedicated to the public domain in March 2026, and the reference shaders are
MIT and Apache-2.0 licensed. Its README asks for credit in distributed software,
so the appendix has one to copy.

The idea starts simple. To find out whether a point is inside an outline, shoot
a ray from it and sum the crossings, +1 for curves crossing one way and -1 for
the other. A non-zero sum means inside.

Doing that with floating point is notoriously fragile. A ray that passes exactly
through the joint of two curves can count both, or neither, and you get a
sparkling line across your shape. Slug's contribution is a small table that
makes this exact.

Shift the curve so that the pixel is at the origin, and look at the *signs* of
its three control points' y values. Those three bits say everything about which
of the quadratic's two roots actually cross y = 0 in the direction that counts,
without computing anything. Eight cases, two bits each, all packed into one
constant:

```slang
uint shift = (y1 < 0.0 ? 1u : 0u) | (y2 < 0.0 ? 2u : 0u) | (y3 < 0.0 ? 4u : 0u);
uint code = (0x2E74u >> shift) & 0x0101u;
```

The root-finding only runs when the table says a crossing exists. And a sign
test can't disagree with itself across two adjoining curves, since the shared
endpoint has the same sign in both. Cracks become impossible.

The second idea is **bands**, for speed. A glyph or a shape might have hundreds
of curves, and testing all of them per pixel is too slow. So split the shape into
horizontal strips. Each strip lists only the curves that touch it, and a pixel
reads just its strip. The lists are sorted by each curve's maximum x, descending,
so the loop can stop at the first curve that lies entirely behind the pixel.

## What's in the buffers

SDL_GPU has no bindless textures or buffers, so there can't be one buffer per
shape. Instead all the curves of every loaded shape go into one big buffer, and
an instance chooses its shape by index. Nothing is rebound between sprites, so the
whole scene is a single instanced draw call.

<<< src/Waffle/Curves/book.lilac#gpu-types >>>

Nothing here describes a layout. Each structure is checked against the
shader's `struct` of the same name, field by field and scalar by scalar,
the first time it is bound (chapter 4), so the fields must have the
shader's names, in its order. `MaterialData` puts its three `Vector4`s
last, where a `float4` needs no padding before it.

`InstanceData` is the one to think about. It's an affine transform (two axes
and a translation) plus a plane for z (`z0`, `z_per_x`, `z_per_y`). A flat sprite
has both slopes at zero. A sprite with a slope is a *facet*, a quad tilted in
depth, and chapter 13 builds walls with visible sides from exactly that.

The other half of a shape is how its surface looks:

<<< src/Waffle/Curves/book.lilac#styles >>>

The next chapter is all about `NormalStyle`. For now it's parameters.

## The book

`ShapeBook` is the CPU's copy of all that, plus the bookkeeping to create it.
You add outlines to it, then `finish` each one.

<<< src/Waffle/Curves/book.lilac#book >>>

A shape is built by adding curves between a `mark` and a `finish`. Everything
is a quadratic. Straight lines are quadratics too, with the control point at the
midpoint, so the shader has only one case.

The winding direction matters. A hole is a contour wound the opposite way, and
that's why `circle` takes a direction.

<<< src/Waffle/Curves/book.lilac#outlines >>>

`ridge` is how the terrain gets its top surface. It treats the height samples as
the control points of a quadratic B-spline, so the curve passes through the
midpoints between samples and its joins are smooth, without any extra work. The
outline then closes around the bottom.

## Cooking a shape

`finish` does the two jobs a loaded shape needs. It builds the bands, and reserves
a rectangle of the normal atlas.

<<< src/Waffle/Curves/book.lilac#finish >>>

`finish_within` exists because of streaming. A chunk's terrain piece is cut to a
rectangle in chapter 18, and the shape must cover exactly that rectangle even
if its curves don't reach the edges.

The atlas is a simple shelf packer, left to right and then start a new row,
and two texels of padding around each shape keep the linear filter from reaching
into a neighbour. Shapes never leave once placed, so nothing fancier is needed.
The chunks in chapter 18 get their atlas space differently.

<<< src/Waffle/Curves/book.lilac#instances >>>

`bake_from` is the second concession to streaming, explained where it's used.

The band construction is at the end, as the structure's private part.

<<< src/Waffle/Curves/book.lilac#bands >>>

`across` is the axis the band runs across, and `along` the axis the ray runs in.
A curve that's flat in `across` can never cross a ray, so it's left out. The
small tolerance keeps a curve that exactly touches a band's boundary in the band.

The file ends with a tiny random number generator. It's here because everything
that places things procedurally needs one that gives the same answer on every
machine.

<<< src/Waffle/Curves/book.lilac#random >>>

## The shader

Here's the module the fragment shaders import. First, the data, which has
to match the Lilac structures, and the layout check ensures it does.

<<< shaders/curves.slang#data >>>

Notice the two solvers. Their near-linear branch (`abs(a.y) < 1/65536`) is
essential: a straight line has `a.y` of about 0, and the quadratic formula
would divide by zero. The clamp on the discriminant takes care of rounding.

Now the inside test, used by every sprite in the G-buffer:

<<< shaders/curves.slang#winding >>>

And the anti-aliased version, kept for text and UI:

<<< shaders/curves.slang#coverage >>>

## Why the G-buffer doesn't use coverage

Slug's anti-aliasing casts two rays and estimates how much of the pixel the shape
covers. That's perfect for text. It would be wrong for a G-buffer, because a
fractional coverage value at an edge would mean a mixture of two surfaces, and you
can't average a normal, a material ID and a depth in any meaningful way. So there
are two rules:

1. The G-buffer uses the one-ray test, a hard inside/outside per sample.
2. If you want smooth edges, render the G-buffer at twice the resolution and
   average the *shaded result*, which is meaningful.

That's the `scale` setting from later chapters: 2 for smooth edges, 1 for crisp
pixel-grid ones. The second option's the right one for the painted look of chapter
16, since it makes hard pixel edges by construction.

There's a further catch for later. Terrain cut into chunks only stays correct for
rays running towards +x, as chapter 18 explains, so `coverage` on those would be
wrong along one axis. It's fine for text and whole shapes, and the main frame
doesn't use it.

## The same test on the CPU

Tools and tests need to agree with the shader, so there's a CPU port of the
winding function. You'll see it used to prove that cutting an outline into pieces
doesn't change what's inside it.

<<< src/Waffle/Curves/winding.lilac#uses,winding >>>
