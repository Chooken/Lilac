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

```lilac
// file: src/Curves/skin.lilac
using Standard
using Standard.Collections
using Gpu
using Shaders

/// One corner of a proxy mesh. The shader's `SkinVertex`.
SkinVertex: structure {
    rest: Vec2
    bone_a: Uint32
    bone_b: Uint32
    weight_b: Float32
    z: Float32

    describe: function (self, check: ref LayoutCheck) nothing {
        check.field[Vec2]("rest", ref self.rest)
        check.field[Uint32]("bone_a", ref self.bone_a)
        check.field[Uint32]("bone_b", ref self.bone_b)
        check.field[Float32]("weight_b", ref self.weight_b)
        check.field[Float32]("z", ref self.z)
    }
}

/// Where a bone has moved rest space to. The shader's `BonePose`.
BonePose: structure {
    axis_x: Vec2
    axis_y: Vec2
    translate: Vec2

    describe: function (self, check: ref LayoutCheck) nothing {
        check.field[Vec2]("axis_x", ref self.axis_x)
        check.field[Vec2]("axis_y", ref self.axis_y)
        check.field[Vec2]("translate", ref self.translate)
    }

    /// Rest space turned by `angle` about `rest_joint`, which lands on `world_joint`.
    about: function (rest_joint: Vec2, world_joint: Vec2, angle: Float32) pose: BonePose {
        c: Float32 = angle.cos()
        s: Float32 = angle.sin()
        axis_x: Vec2 = Vec2.of(c, s)
        axis_y: Vec2 = Vec2.of(0.0 - s, c)
        pose = BonePose {
            axis_x = axis_x
            axis_y = axis_y
            translate = world_joint - (axis_x * rest_joint.x + axis_y * rest_joint.y)
        }
    }

    /// Where this pose puts a rest-space point.
    apply: function (self: BonePose, point: Vec2) Vec2 => self.axis_x * point.x + self.axis_y * point.y + self.translate
}

/// One animated shape, and where its data is in the shared buffers.
SkinnedDraw: structure {
    first_vertex: Uint32
    vertex_count: Uint32
    first_bone: Uint32
    shape: Uint32
    material: Uint32
    flags: Uint32
    z0: Float32
    color: Vec4
}

smooth_step: function (low: Float32, high: Float32, x: Float32) value: Float32 {
    t: Float32 = ((x - low) / (high - low)).clamp(0.0, 1.0)
    value = t * t * (3.0 - 2.0 * t)
}
```

A `BonePose` is two axes and a translation, the same affine shape as an instance.
`about` builds the common case, a rotation around a joint: find the transform that
rotates by `angle` and puts `rest_joint` at `world_joint`. A chain of bones is then
just each child computing its joint's world position through its parent, as
`pose_arm` does in the test scene:

```lilac
upper: BonePose = BonePose.about(Vec2.of(0.0, 0.0), root, shoulder)
joint: Vec2 = Vec2.of(30.0, 0.0)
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

```lilac
// file: src/Curves/skin.lilac
/// Appends a grid of triangles covering `low` to `high` to `out`, weighted
/// for a two-bone chain whose joint is at `joint_x` along x. A character's
/// mesh is this, or something an artist made in the rig tool.
add_limb_mesh: function (out: ref List[SkinVertex], low: Vec2, high: Vec2, columns: Int, joint_x: Float32, blend: Float32) count: Uint32 {
    start: Int = out.get_count()
    width: Float32 = (high.x - low.x) / to_f32(columns)
    i: Int = 0
    loop if i < columns {
        left: Float32 = low.x + to_f32(i) * width
        right: Float32 = left + width
        out.add(skin_corner(left, low.y, joint_x, blend))
        out.add(skin_corner(right, low.y, joint_x, blend))
        out.add(skin_corner(left, high.y, joint_x, blend))
        out.add(skin_corner(right, low.y, joint_x, blend))
        out.add(skin_corner(right, high.y, joint_x, blend))
        out.add(skin_corner(left, high.y, joint_x, blend))
        i += 1
    }
    count = to_u32(out.get_count() - start)
}

skin_corner: function (x: Float32, y: Float32, joint_x: Float32, blend: Float32) SkinVertex => SkinVertex {
    rest = Vec2.of(x, y)
    bone_a = 0
    bone_b = 1
    weight_b = smooth_step(joint_x - blend, joint_x + blend, x)
    z = 0.0
}
```

## The vertex shader

The shared part blends the two poses. Note that it returns the blended *axes* as
well as the position, since the normal has to be rotated with the bone.

```slang
// file: shaders/skin_common.slang
// Skeletal animation moves a small proxy mesh. The curves never move: each
// fragment gets its rest-pose position by interpolation and tests that
// against the unchanged outline, so a bent limb costs the same as a straight
// one and its edges stay sharp.
struct SkinVertex {
    float2 rest;        // where this vertex is in the shape's own space
    uint bone_a;
    uint bone_b;
    float weight_b;     // bone_a gets the rest
    float z;            // added to the character's z: parallax per point
};

struct BonePose {
    float2 axis_x;      // rest space to world
    float2 axis_y;
    float2 translate;
};

StructuredBuffer<SkinVertex> skin;
StructuredBuffer<BonePose> bones;

struct Skinned {
    float2 rest;
    float2 world;
    float2 axis_x;
    float2 axis_y;
    float z;
};

Skinned skin_vertex(uint vertex, uint first_vertex, uint first_bone) {
    SkinVertex v = skin[first_vertex + vertex];
    BonePose a = bones[first_bone + v.bone_a];
    BonePose b = bones[first_bone + v.bone_b];
    float wb = v.weight_b;
    float wa = 1.0 - wb;
    Skinned s;
    s.rest = v.rest;
    s.axis_x = a.axis_x * wa + b.axis_x * wb;
    s.axis_y = a.axis_y * wa + b.axis_y * wb;
    s.world = s.axis_x * v.rest.x + s.axis_y * v.rest.y + a.translate * wa + b.translate * wb;
    s.z = v.z;
    return s;
}
```

The per-vertex `z` is the other tool for the 2.5D look. It adds to the character's
depth per vertex, so a nose can sit closer to the camera than an ear and shift
differently as the character turns. Chapter 13 has more on this.

The G-buffer vertex shader for characters feeds the same fragment shader as the
static sprites. The fragment shader can't tell the difference, because a skinned
character just supplies a different `local` coordinate.

```slang
// file: shaders/Skinned.vert.slang
// One animated character into the G-buffer.
#include "sprite_common.slang"

struct SkinnedParams {
    float2 camera;
    float2 half_view;
    float distance;
    float z_near;
    float z_far;
    uint first_vertex;
    uint first_bone;
    uint shape;
    uint material;
    uint flags;
    float z0;
    float4 color;
};

ConstantBuffer<SkinnedParams> params;

#include "skin_common.slang"

[shader("vertex")]
VsOut vs_main(uint vertex : SV_VertexID) {
    Skinned s = skin_vertex(vertex, params.first_vertex, params.first_bone);
    float z = params.z0 + s.z;

    VsOut o;
    o.clip = pinhole(s.world, z, params.camera, params.half_view, params.distance, params.z_near, params.z_far);
    o.local = s.rest;
    o.shape = params.shape;
    o.material = params.material;
    o.tangent = float3(normalize(s.axis_x), 0.0);
    o.bitangent = float3(normalize(s.axis_y), 0.0);
    o.flags = params.flags;
    o.z = z;
    o.color = params.color;
    o.pixels_per_unit = length(s.axis_x) * params.distance / (params.distance + z);
    return o;
}
```

Characters should cast shadows and block light too, so a second vertex shader
draws the same mesh into the light domain. It's the same skinning with a different
projection, covered in chapter 10.

```slang
// file: shaders/SkinnedOccluder.vert.slang
// One animated character into the light domain.
#include "sprite_common.slang"

struct SkinnedOccluderParams {
    float2 domain_origin;
    float2 domain_size;
    uint first_vertex;
    uint first_bone;
    uint shape;
    uint material;
    float4 color;
};

ConstantBuffer<SkinnedOccluderParams> params;

#include "skin_common.slang"

[shader("vertex")]
VsOut vs_main(uint vertex : SV_VertexID) {
    Skinned s = skin_vertex(vertex, params.first_vertex, params.first_bone);
    float2 uv = (s.world - params.domain_origin) / params.domain_size;

    VsOut o;
    o.clip = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.5, 1.0);
    o.local = s.rest;
    o.shape = params.shape;
    o.material = params.material;
    o.tangent = float3(1, 0, 0);
    o.bitangent = float3(0, 1, 0);
    o.flags = 1;
    o.z = 0;
    o.color = params.color;
    o.pixels_per_unit = 1.0;
    return o;
}
```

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
