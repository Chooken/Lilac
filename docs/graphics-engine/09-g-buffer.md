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

```slang
// file: shaders/material_common.slang
// How a surface takes light. Indexed by the instance's `material`.
struct Material {
    float stepped;          // 1: this surface takes the style's stepped light
    float translucency;
    float edge;             // above 0: lit from its nearest air, fading inwards
    float emission;         // multiplies the instance colour
    float4 shadow_tint;     // albedo multiplier where the light is low
    float4 light_tint;      // ... and where it is high
    float4 outline;         // rgb; a = width in final pixels, 0 for none
};

StructuredBuffer<Material> materials;

// The baked atlas's blue channel holds the distance in from the edge, in
// local units, over this range.
static const float BAKED_DISTANCE_RANGE = 16.0;
```

```slang
// file: shaders/sprite_common.slang
// What the vertex shaders agree on.
struct Instance {
    float2 axis_x;      // world per local x
    float2 axis_y;      // world per local y
    float2 translate;
    float2 bounds_min;  // the part of local space the quad covers
    float2 bounds_max;
    float z0;           // z at the local origin
    float z_per_x;      // z per local x: a slope makes the sprite a facet
    float z_per_y;
    uint shape;
    uint material;
    uint flags;
    float4 color;
};

struct VsOut {
    float4 clip : SV_Position;
    float2 local : TEXCOORD0;
    nointerpolation uint shape : TEXCOORD1;
    nointerpolation uint material : TEXCOORD2;
    float3 tangent : TEXCOORD3;
    float3 bitangent : TEXCOORD4;
    nointerpolation uint flags : TEXCOORD5;
    float z : TEXCOORD6;
    float4 color : TEXCOORD7;
    float pixels_per_unit : TEXCOORD8;     // final pixels per local unit
};

// Two triangles from six vertex indices; no vertex buffer.
float2 corner_of(uint vertex) {
    uint corner = ((0x1Au >> vertex) & 1u) | (((0x34u >> vertex) & 1u) << 1);
    return float2(corner & 1u, corner >> 1u);
}

// The pinhole camera. Everything parallaxes because x and y are divided by
// w = (D + z) / D; a sloped sprite gets perspective-correct curves for free.
float4 pinhole(float2 world, float z, float2 camera, float2 half_view, float distance, float z_near, float z_far) {
    float view = distance + z;
    float near_view = distance + z_near;
    float far_view = distance + z_far;
    return float4(
        (world.x - camera.x) / half_view.x,
        -(world.y - camera.y) / half_view.y,
        far_view * (view - near_view) / ((far_view - near_view) * distance),
        view / distance
    );
}
```

The bit trick in `corner_of` is two triangles packed into two constants: for
vertex numbers 0 to 5, `0x1A` and `0x34` give the x and y of each corner. They
produce `(0,0) (1,0) (0,1) (1,0) (1,1) (0,1)`.

`pinhole` is the whole camera. Chapter 13 is about what that gives you, but read
it now and notice how little it is. The x and y scale one world unit to one final
pixel at z = 0, and `w = (D+z)/D` does the rest. Because `w` differs across a
sloped quad, the rasterizer's perspective-correct interpolation of `local` means
the curves on it come out correctly foreshortened, with no extra code.

## The vertex and fragment shaders

The vertex shader expands each instance to a quad covering its shape's bounds.

```slang
// file: shaders/Sprite.vert.slang
// Static and rigid shapes: one quad per instance.
#include "sprite_common.slang"

struct CameraParams {
    float2 camera;      // the world point at the screen's centre
    float2 half_view;   // half the view, in final pixels
    float distance;     // D, the camera's distance from z = 0
    float z_near;
    float z_far;
};

ConstantBuffer<CameraParams> params;
StructuredBuffer<Instance> instances;

[shader("vertex")]
VsOut vs_main(uint vertex : SV_VertexID, uint instance : SV_InstanceID) {
    Instance item = instances[instance];
    float2 local = corner_of(vertex) * (item.bounds_max - item.bounds_min) + item.bounds_min;
    float2 world = item.axis_x * local.x + item.axis_y * local.y + item.translate;
    float z = item.z0 + item.z_per_x * local.x + item.z_per_y * local.y;

    VsOut o;
    o.clip = pinhole(world, z, params.camera, params.half_view, params.distance, params.z_near, params.z_far);
    o.local = local;
    o.shape = item.shape;
    o.material = item.material;
    o.tangent = normalize(float3(item.axis_x, item.z_per_x));
    o.bitangent = normalize(float3(item.axis_y, item.z_per_y));
    o.flags = item.flags;
    o.z = z;
    o.color = item.color;
    o.pixels_per_unit = length(float3(item.axis_x, item.z_per_x)) * params.distance / (params.distance + z);
    return o;
}
```

The fragment shader discards what's outside the outline, then fills the targets.

```slang
// file: shaders/Gbuffer.frag.slang
// The G-buffer: a hard inside test per S-times pixel, a normal from the
// shape's baked atlas, a material from the table.
#include "sprite_common.slang"

Sampler2D<float4> normals;

#include "curves_common.slang"

struct GBuffer {
    float4 albedo : SV_Target0;     // rgb, a = 1 where something was drawn
    float2 normal : SV_Target1;     // x, y; z faces the camera
    float4 light : SV_Target2;      // emission, a = z
    float4 surface : SV_Target3;    // material / 255, outline, unused, occluder
};

[shader("fragment")]
GBuffer fs_main(VsOut input) {
    Shape shape = shapes[input.shape];
    if (winding_number(shape, input.local) == 0) {
        discard;
    }
    Material material = materials[input.material];

    float2 uv = shape.atlas_origin + (input.local - shape.origin) * shape.atlas_scale;
    float4 sampled = normals.SampleLevel(uv, 0);
    float2 baked = sampled.xy * 2.0 - 1.0;
    float baked_z = sqrt(saturate(1.0 - dot(baked, baked)));

    // z in the world grows away from the camera; `front` faces it.
    float3 front = -cross(input.tangent, input.bitangent);
    float3 n = normalize(input.tangent * baked.x + input.bitangent * baked.y + front * baked_z);

    float pixels_in = sampled.b * BAKED_DISTANCE_RANGE * input.pixels_per_unit;
    float outline = pixels_in < material.outline.a ? 1.0 : 0.0;

    GBuffer o;
    o.albedo = float4(input.color.rgb, 1.0);
    o.normal = n.xy;
    o.light = float4(input.color.rgb * material.emission, input.z);
    o.surface = float4(float(input.material) / 255.0, outline, 0.0, float(input.flags & 1u));
    return o;
}
```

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

```lilac
// file: src/Render/gbuffer.lilac
using Standard
using Standard.Collections
using SDL.C
using Gpu
using Shaders
using Curves

/// Draws every curve into the surfaces the shading reads, `Tools.scale`
/// times the final size per axis.
GBufferPass: structure {
    private {
        sprites: ref Program
        skinned: ref Program
        albedo: Texture
        normal: Texture
        light: Texture
        surface: Texture
        depth: Texture
    }

    new: function (tools: Tools) pass: GBufferPass {
        w: Int = FINAL_W * tools.scale
        h: Int = FINAL_H * tools.scale
        depth_format: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_D32_FLOAT
        if not SDL_GPUTextureSupportsFormat(ref tools.device, depth_format, SDL_GPU_TEXTURETYPE_2D, SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET) {
            depth_format = SDL_GPU_TEXTUREFORMAT_D24_UNORM
        }
        colors: List[SDL_GPUTextureFormat] = List[SDL_GPUTextureFormat].new()
        colors.add(SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM)
        colors.add(SDL_GPU_TEXTUREFORMAT_R16G16_FLOAT)
        colors.add(SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT)
        colors.add(SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM)
        desc: GraphicsDesc {
            colors = colors
            blend = .Opaque
            depth = depth_format
            depth_test = true
            depth_write = true
        }
        pass = GBufferPass {
            sprites = ref tools.library.graphics("Sprite.vert", "Gbuffer.frag", desc)
            skinned = ref tools.library.graphics("Skinned.vert", "Gbuffer.frag", desc)
            albedo = tools.drawn(SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM, w, h)
            normal = tools.drawn(SDL_GPU_TEXTUREFORMAT_R16G16_FLOAT, w, h)
            light = tools.drawn(SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, w, h)
            surface = tools.drawn(SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM, w, h)
            depth = tools.keep(Texture.create(ref tools.device, depth_format, SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET, to_u32(w), to_u32(h)))
        }
    }

    run: function (self, frame: ref Frame) nothing {
        self.prepare(ref self.sprites, ref frame)
        self.sprites.storage[InstanceData]("instances", frame.scene.instances)
        self.prepare(ref self.skinned, ref frame)
        self.skinned.storage[SkinVertex]("skin", frame.scene.skin)
        self.skinned.storage[BonePose]("bones", frame.scene.bones)

        targets: @array(SDL_GPUColorTargetInfo, 4) = @array(SDL_GPUColorTargetInfo, 4) {}
        @array_at(ref targets, 0x0) = clearing(self.albedo)
        @array_at(ref targets, 0x1) = clearing(self.normal)
        @array_at(ref targets, 0x2) = clearing(self.light)
        @array_at(ref targets, 0x3) = clearing(self.surface)
        depth: SDL_GPUDepthStencilTargetInfo = zeroed[SDL_GPUDepthStencilTargetInfo]()
        depth.texture = ref self.depth.handle
        depth.clear_depth = 1.0
        depth.load_op = SDL_GPU_LOADOP_CLEAR
        depth.store_op = SDL_GPU_STOREOP_DONT_CARE
        depth.stencil_load_op = SDL_GPU_LOADOP_DONT_CARE
        depth.stencil_store_op = SDL_GPU_STOREOP_DONT_CARE
        pass: ref SDL_GPURenderPass = ref SDL_BeginGPURenderPass(ref frame.cmd, ref @array_at(ref targets, 0x0), 4, ref depth)
        self.sprites.bind(ref frame.cmd, ref pass)
        SDL_DrawGPUPrimitives(ref pass, 6, frame.scene.instance_count, 0, 0)
        i: Int = 0
        loop if i < frame.scene.characters.get_count() {
            one: SkinnedDraw = frame.scene.characters.read(i)
            self.skinned.set[Uint32]("first_vertex", one.first_vertex)
            self.skinned.set[Uint32]("first_bone", one.first_bone)
            self.skinned.set[Uint32]("shape", one.shape)
            self.skinned.set[Uint32]("material", one.material)
            self.skinned.set[Uint32]("flags", one.flags)
            self.skinned.set[Float32]("z0", one.z0)
            self.skinned.set[Vec4]("color", one.color)
            self.skinned.bind(ref frame.cmd, ref pass)
            SDL_DrawGPUPrimitives(ref pass, one.vertex_count, 1, 0, 0)
            i += 1
        }
        SDL_EndGPURenderPass(ref pass)

        frame.board.publish("albedo", self.albedo)
        frame.board.publish("normal", self.normal)
        frame.board.publish("light", self.light)
        frame.board.publish("surface", self.surface)
    }

    private {
        prepare: function (self, program: ref Program, frame: ref Frame) nothing {
            frame.bind_camera(ref program)
            program.set[Float32]("z_near", frame.view.z_near)
            program.set[Float32]("z_far", frame.view.z_far)
            program.texture("normals", frame.scene.normals, ref frame.tools.linear)
            frame.scene.bind_shapes(ref program)
        }
    }
}
```

This pass is your first full example of the shape every pass takes: `new` creates
programs and targets through `Tools`, `run` sets what the shaders need, draws, and
publishes.

Two remarks. `prepare` is called for both programs before any drawing, since
uniforms and bindings belong to the `Program` objects, and they need to be in
place before `bind` pushes them. And depth uses `D32_FLOAT` if the device has it,
falling back to `D24`, as not every GPU supports both. Its contents are not needed
after this pass, so its store op is `DONT_CARE`.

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
