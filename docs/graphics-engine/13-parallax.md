# 13. Parallax as a first-class citizen

Most 2D engines fake parallax: each layer has a scroll factor, you set it by eye, and
the layers don't relate to each other. This engine has one camera, a pinhole, and
everything is at a real depth. You've already seen all the code. It's the single
function `pinhole` from chapter 9. This chapter explains what you get from it.

## The whole camera

A point at world position `(x, y)` and depth `z` projects to

```text
screen = (world - camera) * D / (D + z)
```

`D` is the camera's distance from the plane z = 0, 600 here. At z = 0 the scale is 1,
so one world unit is one final pixel, and the game plays out at a pixel-exact
scale. Other depths scale and scroll by `D / (D + z)`:

| z | Scroll speed and size | Used for |
| --- | --- | --- |
| -150 | 1.33 | Foreground bushes, passing faster than the camera |
| 0 | 1.00 | The world the game is played on |
| 320 | 0.65 | Middle hills |
| 900 | 0.40 | Far hills |
| 2500 | 0.19 | Clouds |

So you don't set a scroll factor at all. You put a thing at a depth, and it scrolls
correctly, shrinks correctly, and sorts correctly in the depth buffer. A far hill
needs to be drawn larger to look the right size, because the camera shrinks it, by the
factor `(D + z) / D`.

Why does this work without a projection matrix? Clip space divides x and y by w, so
`w = (D + z) / D` is all there is to the projection. The x and y just need scaling
into [-1, 1], which is what `half_view` is for.

## A wall you can see the side of

Here's the feature that a parallax scroll factor can't give you: different parts of
one shape moving differently, so that a wall shows its side as you walk up to it.
Moving control points isn't how to do it, for the reasons in chapter 7. **Tilt the
quad instead.**

An instance has `axis_x`, `axis_y` and a plane for z. Set them so that the shape's local
x direction runs into the screen, and no longer across it:

```lilac
side: InstanceData = book.instance(wall_side, MATERIAL_STONE, 0, rgb(0.42, 0.40, 0.38))
side.axis_x = Vector2.new(0.0, 0.0)    // local x doesn't move across the world...
side.z_per_x = 1.0                 // ...it goes into it
side.translate = Vector2.new(10.0, 0.0)
```

This puts a 120-unit-long rectangle at world x = 10, running from z = 0 to z = 120.
When the camera is directly in line with it, you see nothing, because it's edge-on.
As the camera moves right, the far end lags behind, the quad opens up, and you see the
wall's side.

The rasterizer makes it correct automatically. The quad's four corners have different
`w` values, so the interpolated local coordinate is perspective-correct, and the curves
on the side foreshorten as they should. The G-buffer's tangent frame gets `z_per_x`
too, so the normal points sideways and the side gets different light than the face.

![A wall with a visible side](images/above.png)

*The wall at the left of the picture. Its side, going back into the scene, is one
tilted instance.*

A shape can be cut into facets as finely as you like. A cylinder could be several
strips, a staircase could be alternating flats and risers. Each is one instance.

## Parallax on a character

A skinned mesh has a `z` per vertex. Give a character's near arm a z of -3 and its far
arm a z of +3, and they'll separate slightly as the character moves across the screen.
At this resolution, that's an effect of a pixel or two, and it's the kind of pixel or
two that reads as "this isn't a flat sprite".

## Depth and light

The light field solves the plane z = 0. Two things follow:

- Only things at z of about 0 should be in the occluder list, the first `occluder_count`
  instances. `Occluder`'s vertex stage ignores depth altogether. A tree at z = -2 can be drawn flat
  and still count as the same plane.
- Things far from the plane get less and less of the cascades as `gi` fades out, between
  80 and 260 units from the plane, by default. They're lit by the sun, ambient light
  and fog instead. Far hills get their atmosphere from the fog, not from global
  illumination.

This is the honest limit of the design. A torch at z = 0 can't light a wall at z = 300,
and a light on a background layer can't be cast into the foreground. For a
sidescroller that's almost always what you want anyway: the game happens in one plane,
and everything else is scenery.

## Distance haze

Fog handles this with no extra code. Its slices run from z = 0 to `z_end`, so the
farther a surface is, the more fog is in front of it. A far hill fades toward the fog
colour, with the sun shaft through the air in front of it. The classic aerial
perspective comes out of the physics.

One detail: it starts at z = 0, so a foreground element with negative z has no fog in
front of it, which keeps the foreground crisp and dark. It frames the picture as a
silhouette, the way a painter does.

## Rules of thumb

- Never scale a thing to make it look far. Put it far.
- Keep the first layer in front of the game (negative z) sparse and dark. It passes
  quickly and draws the eye.
- Depths around 300 to 1000 give the strongest sense of layered space. Very large z
  values converge on barely moving at all.
- `z_near` and `z_far` in `View` bound the depth buffer. Anything outside them is
  clipped, so make sure they cover everything, but don't make them much bigger than
  needed.
