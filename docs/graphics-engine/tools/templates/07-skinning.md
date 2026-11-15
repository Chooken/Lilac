# 7. Skeletal animation without moving a curve

The tempting way to animate an outline is to move its control points with the
bones. Don't. It sounds natural and it's wrong in three ways:

1. The bands were computed from the curves' positions. Moved curves need new
   bands, every frame, for every character.
2. Bent curves self-intersect, and the winding test faithfully reports the
   resulting nonsense.
3. Quadratics don't stay quadratic under a blend of transforms, so you'd only be
   approximating anyway.

The right way is the one 3D engines use for a skinned mesh with a texture: **move
the mesh and leave the texture alone.** Here the "texture" is the outline. Each
character is drawn as a small proxy mesh of triangles, and each vertex remembers
where it was in the *rest pose*. The rasterizer interpolates that rest position
for every fragment. The fragment shader runs the ordinary inside test on the
rest-pose point, against the unchanged outline.

```text
  rest pose (outline stored)          posed (mesh moved)

  +---+---+---+---+---+                      +--+
  |   ___________     |                     / _/|
  |  (___________)    |   ---------->   +--+ / /+
  +---+---+---+---+---+                 | / / / |
                                        +/_/ +--+
                                         +---+
```

Consequences: a bent limb costs the same as a straight one, its edges are as sharp
as ever, the bands never change, and the baked normals still apply, once rotated
by the mesh's local frame. A proxy mesh only needs enough triangles to bend
smoothly, not to follow the outline. It just has to cover it in every pose.

## The data

<<< src/Waffle/Curves/skin.lilac#data >>>

A `BonePose` is two axes and a translation, the same affine shape as an instance.
`about` builds the common case, a rotation around a joint: find the transform that
rotates by `angle` and puts `rest_joint` at `world_joint`. A chain of bones is then
just each child computing its joint's world position through its parent, as
`pose_arm` does in the test scene:

```lilac
upper: BonePose = BonePose.about(Vector2.new(0.0, 0.0), root, shoulder)
joint: Vector2 = Vector2.new(30.0, 0.0)
lower: BonePose = BonePose.about(joint, upper.apply(joint), shoulder + elbow)
```

This is two-bone linear blend skinning. The vertex shader mixes the two poses'
axes and translations with one weight, which is cheap and simple, and has the
standard weakness: past about 120 degrees of bend, a limb starts to collapse like
a candy wrapper, because averaged rotations shrink. At this resolution it's rarely
visible. If it is, add a joint.

The rig format is yours to choose. A character only has to produce one `SkinVertex`
list and one `BonePose` per bone per frame. Authoring is where it gets hard:
either write a small tool, or import from a skeletal animation package and convert.

## A mesh to bend

For a limb, a strip of quads with weights that blend across the joint is enough.
A 16-column strip with an 8-unit blend bends smoothly:

<<< src/Waffle/Curves/skin.lilac#mesh >>>

## The vertex shader

The shared part blends the two poses. Note that it returns the blended *axes* as
well as the position, since the normal has to be rotated with the bone.

<<< shaders/skin.slang >>>

The per-vertex `z` is the other tool for the 2.5D look. It adds to the character's
depth per vertex, so a nose can sit closer to the camera than an ear and shift
differently as the character turns. Chapter 13 has more on this.

A character is drawn by the shader `Skinned`, whose vertex entry point
skins and whose fragment entry point is the static sprites' own: it imports
the G-buffer's fragment code, so the fragment shader can't tell the
difference, because a skinned character just supplies a different `local`
coordinate. That file comes in chapter 9, with the G-buffer. Characters
should cast shadows and block light too, so `SkinnedOccluder` draws the
same mesh into the light domain, with the same skinning and a different
projection; it comes in chapter 10.

## Things that will bite you

The mesh must **cover the outline in every pose**. If a thin mesh passes over
a curve's bulge, the outline is clipped by the triangle's edge. Pad it, as the test
scene does: the arm's outline reaches ±9 units, and its mesh ±10.

SDL_GPU requires `first_vertex` to be 0 when the shader reads `SV_VertexID`, so a
character's starting position in the buffer is passed as the uniform
`first_vertex`, and added by hand in `skin_vertex`.

Each character is one draw call, with its own uniforms. That's fine for dozens of
characters. If you need hundreds, put the `SkinnedDraw` data into a storage buffer
and index it with `SV_InstanceID`, as the sprites do.
