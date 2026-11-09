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

```slang
// file: shaders/Shade.comp.slang
// Deferred shading, per S-times pixel. Solid surfaces take their light from
// the nearest air and let it fade inwards, which is both the edge light and
// the subsurface look; everything else reads the cascades where it stands.
struct ShadeParams {
    float2 camera;
    float2 half_view;
    float2 domain_origin;
    float2 domain_size;
    float2 probes;
    float spacing;
    float distance;
    float scale;
    float elevation;
    float gi_near;
    float gi_far;
    float4 sun_direction;   // towards the sun; z towards the camera
    float4 sun_color;
    float4 ambient;
    float4 edge_depth;      // pixels for light to fall to 1/e, per channel
    float water_left;
    float water_right;
    float water_level;
    float water_z_near;
    float water_z_far;
    float4 water_extinction;
    float bands_per_stop;   // light comes in steps, this many per doubling; 0 is smooth
};

ConstantBuffer<ShadeParams> params;
Sampler2D<float4> albedo;
Sampler2D<float2> normal;
Sampler2D<float4> light;
Sampler2D<float4> surface;
Sampler2D<float4> cascade0;
Sampler2D<float> sun;
Sampler2D<float2> air;

#include "material_common.slang"

[format("rgba16f")] RWTexture2D<float4> output;

#include "rc_common.slang"
```

```slang
// file: shaders/Shade.comp.slang
[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    int3 texel = int3(id.xy, 0);
    float4 base = albedo.Load(texel);
    if (base.a < 0.5) {
        output[id.xy] = float4(0, 0, 0, 0);
        return;
    }
    float2 nxy = normal.Load(texel).xy;
    float3 n = float3(nxy, sqrt(saturate(1.0 - dot(nxy, nxy))));
    float4 li = light.Load(texel);
    float4 mat = surface.Load(texel);
    Material material = materials[uint(mat.r * 255.0 + 0.5)];

    float2 screen = (float2(id.xy) + 0.5) / params.scale - params.half_view;
    float w = (params.distance + li.a) / params.distance;
    float2 world = params.camera + screen * w;
    float2 here = world - params.domain_origin;

    // Far layers are outside what the light domain knows.
    float gi = 1.0 - smoothstep(params.gi_near, params.gi_far, abs(li.a));

    float2 lookup = here;
    float3 fade = float3(1, 1, 1);
    bool inside_domain = all(here >= 0.0) && all(here < params.domain_size);
    if (mat.a > 0.5 && inside_domain && material.edge > 0.0) {
        // A solid pixel: its light is the light at its nearest air.
        float2 nearest = air.Load(int3(int2(floor(here)), 0)).xy;
        float2 out_of_it = nearest - here;
        float d = length(out_of_it);
        lookup = nearest + (d > 1e-3 ? out_of_it / d : float2(0, 0)) * 1.5;
        fade = exp(-d / params.edge_depth.rgb);
    }

    float3 gathered = gather_at(lookup, n, params.elevation, params.probes, params.spacing);
    float3 diffuse = lerp(params.ambient.rgb, gathered, gi);

    float sun_visible = sun.SampleLevel(saturate(lookup / params.domain_size), 0).r;
    if (!inside_domain || gi <= 0.0) { sun_visible = 1.0; }
    float underwater = world.y - params.water_level;
    float column = params.camera.x + screen.x;
    bool in_slab = column > params.water_left && column < params.water_right
        && li.a > params.water_z_near && li.a < params.water_z_far;
    float3 sun_light = params.sun_color.rgb * sun_visible * max(dot(n, params.sun_direction.xyz), 0.0);
    if (underwater > 0.0 && in_slab) {
        sun_light *= exp(-params.water_extinction.rgb * underwater / max(-params.sun_direction.y, 0.1));
    }

    // Thin things let light through from behind.
    float3 behind = float3(0, 0, 0);
    if (material.translucency > 0.0) {
        float3 back = gather_at(lookup, float3(-n.xy, n.z), params.elevation, params.probes, params.spacing);
        behind = lerp(params.ambient.rgb, back, gi) * material.translucency * base.rgb;
    }
```

```slang
// file: shaders/Shade.comp.slang
    // The style: light comes in steps, and its level picks a tint, so
    // shadows can turn blue and highlights yellow.
    float3 incoming = (diffuse + sun_light) * fade + behind;
    float luma = max(dot(incoming, float3(0.3, 0.59, 0.11)), 1e-4);
    float level = luma;
    if (params.bands_per_stop > 0.0 && material.stepped > 0.5) {
        level = pow(2.0, round(log2(luma) * params.bands_per_stop) / params.bands_per_stop);
    }
    float3 tint = lerp(material.shadow_tint.rgb, material.light_tint.rgb, smoothstep(0.05, 1.3, level));
    float3 color = base.rgb * tint * incoming * (level / luma) + li.rgb;
    if (mat.g > 0.5) {
        color = material.outline.rgb * saturate(luma * 0.5 + 0.1);
    }
    output[id.xy] = float4(color, 1.0);
}
```

## Resolving

If the G-buffer is at twice the final size, the four shaded samples have to become
one pixel. This is where the anti-aliasing from chapter 5 actually happens, by
averaging *shaded colour*.

Pixels with no surface let the sky show through by that fraction, so a soft edge
against the sky is a real blend.

```slang
// file: shaders/Resolve.comp.slang
// S-times shaded pixels down to the final size, over the background. Alpha keeps one
// z for the fog and the water: the farthest drawn one, so a silhouette's
// blended pixel is treated as what is behind it and never shows through
// water it should be under.
struct ResolveParams {
    int scale;
};

ConstantBuffer<ResolveParams> params;
Sampler2D<float4> shaded;
Sampler2D<float4> light;
Sampler2D<float4> background;
[format("rgba16f")] RWTexture2D<float4> output;

static const float NOTHING = 60000.0;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float4 sum = 0;
    float farthest = -NOTHING;
    for (int y = 0; y < params.scale; y++) {
        for (int x = 0; x < params.scale; x++) {
            int3 at = int3(int2(id.xy) * params.scale + int2(x, y), 0);
            float4 one = shaded.Load(at);
            sum += one;
            if (one.a > 0.5) {
                farthest = max(farthest, light.Load(at).a);
            }
        }
    }
    float samples = float(params.scale * params.scale);
    float coverage = sum.a / samples;
    float3 color = sum.rgb / samples + background.Load(int3(id.xy, 0)).rgb * (1.0 - coverage);
    output[id.xy] = float4(color, coverage > 0.0 ? farthest : NOTHING);
}
```

The alpha channel of this output carries one depth for the fog and water. There's a
subtle bug waiting there. A pixel on a silhouette, half tree and half far sky, has
two depths. If it used the nearest, the blended pixel would be treated as being in
front of the water it's actually behind, and a bright line appears around everything
standing in water. Keeping the *farthest* drawn z makes a silhouette's edge pixel
behave as what's behind it.

## The pass

```lilac
// file: src/Render/shade.lilac
using Standard
using SDL.C
using Gpu
using Shaders
using Curves

ShadeSettings: structure {
    /// How far the gathered directions lift out of the plane.
    elevation: Float32
    /// Layers this far from z = 0 (near) fade to the ambient light (far),
    /// because the light field only knows about the plane z = 0.
    gi_near: Float32
    gi_far: Float32

    DEFAULT: ShadeSettings => ShadeSettings { elevation = 0.6, gi_near = 80.0, gi_far = 260.0 }
}

/// The G-buffer lit, then folded down to the final size over `background`.
/// Publishes `color`: the picture so far, with z in its alpha.
ShadePass: structure {
    settings: ShadeSettings

    private {
        shade: ref Program
        resolve: ref Program
        shaded: Texture
        resolved: Texture
    }

    new: function (tools: Tools, settings: ShadeSettings) ShadePass => ShadePass {
        settings = settings
        shade = ref tools.library.compute("Shade.comp")
        resolve = ref tools.library.compute("Resolve.comp")
        shaded = tools.target(SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, FINAL_W * tools.scale, FINAL_H * tools.scale)
        resolved = tools.target(SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, FINAL_W, FINAL_H)
    }

    run: function (self, frame: ref Frame) nothing {
        lighting: Lighting = frame.lighting
        frame.bind_camera(ref self.shade)
        frame.bind_light_field(ref self.shade)
        frame.bind_water_extent(ref self.shade)
        self.shade.set[Float32]("scale", to_f32(frame.tools.scale))
        self.shade.set[Float32]("bands_per_stop", lighting.style.bands_per_stop)
        self.shade.set[Float32]("elevation", self.settings.elevation)
        self.shade.set[Float32]("gi_near", self.settings.gi_near)
        self.shade.set[Float32]("gi_far", self.settings.gi_far)
        self.shade.set[Vec4]("sun_direction", lighting.sun_direction)
        self.shade.set[Vec4]("sun_color", lighting.sun_color)
        self.shade.set[Vec4]("ambient", lighting.ambient)
        self.shade.set[Vec4]("edge_depth", lighting.edge_depth)
        self.shade.set[Vec4]("water_extinction", frame.water.extinction)
        self.shade.storage[MaterialData]("materials", frame.scene.materials)
        frame.read(ref self.shade, "albedo")
        frame.read(ref self.shade, "normal")
        frame.read(ref self.shade, "light")
        frame.read(ref self.shade, "surface")
        frame.read_linear(ref self.shade, "sun")
        frame.read(ref self.shade, "air")
        self.shade.image("output", self.shaded)
        self.shade.dispatch(ref frame.cmd, self.shaded.width, self.shaded.height)

        self.resolve.set[Int32]("scale", to_i32(frame.tools.scale))
        self.resolve.texture("shaded", self.shaded, ref frame.tools.nearest)
        frame.read(ref self.resolve, "light")
        frame.read(ref self.resolve, "background")
        self.resolve.image("output", self.resolved)
        self.resolve.dispatch(ref frame.cmd, self.resolved.width, self.resolved.height)
        frame.board.publish("color", self.resolved)
    }
}
```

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
