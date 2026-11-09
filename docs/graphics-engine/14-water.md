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

```slang
// file: shaders/Water.comp.slang
// A slab of water seen through a pinhole. The whole effect is one piece of
// geometry: where each view ray enters and leaves the slab. Above, at or
// below the surface, the same code runs, so a camera at the waterline splits
// the screen at the horizon with no special case.
struct WaterParams {
    float2 camera;
    float2 half_view;
    float2 domain_origin;
    float2 domain_size;
    float2 probes;
    float spacing;
    float distance;
    float left;             // the slab's extent: world x
    float right;
    float level;            // world y of the surface
    float z_near;
    float z_far;
    float time;
    float4 extinction;      // per world pixel, per channel
    float4 scatter;         // the water's own colour
    float4 waterline;       // rgb: tint; a: thickness in final pixels, 0 for none
    float4 sky;
};

ConstantBuffer<WaterParams> params;
Sampler2D<float4> color;
Sampler2D<float4> cascade0;
[format("rgba16f")] RWTexture2D<float4> output;

#include "rc_common.slang"

static const float NOTHING = 50000.0;   // Resolve leaves 60000 where only the sky is
```

```slang
// file: shaders/Water.comp.slang
// The ripples' slope along the screen.
float ripple(float x, float z) {
    float t = params.time;
    return sin(x * 0.11 + z * 0.05 + t * 1.3) * 0.5
         + sin(x * 0.23 - z * 0.09 - t * 1.9) * 0.3
         + sin(x * 0.47 + z * 0.17 + t * 2.7) * 0.2;
}

// The long waves alone: how far the edge of the water rises and falls.
float swell(float x) {
    float t = params.time;
    return sin(x * 0.07 + t * 1.1) * 0.6 + sin(x * 0.17 - t * 1.6) * 0.4;
}

float3 fetch(float x, float y) {
    int2 at = clamp(int2(floor(float2(x, y))), int2(0, 0), int2(params.half_view * 2.0) - 1);
    return color.Load(int3(at, 0)).rgb;
}

float z_at(float x, float y) {
    int2 at = clamp(int2(floor(float2(x, y))), int2(0, 0), int2(params.half_view * 2.0) - 1);
    return color.Load(int3(at, 0)).a;
}
```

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

```slang
// file: shaders/Water.comp.slang
// The interval of the view ray (t = 1 is z = 0) inside the slab, up to `limit`.
float2 slab_interval(float2 s, float h, float limit) {
    float D = params.distance;
    float t0 = (D + params.z_near) / D;
    float t1 = min((D + params.z_far) / D, limit);
    // Below the surface: s.y * t > h.
    if (abs(s.y) < 1e-4) {
        if (h > 0.0) { return float2(1.0, 0.0); }
    } else if (s.y > 0.0) {
        t0 = max(t0, h / s.y);
    } else {
        t1 = min(t1, h / s.y);
    }
    return float2(t0, t1);
}

// Light in the water at a world point, from the cascades.
float3 water_light(float2 world) {
    float2 here = clamp(world - params.domain_origin, float2(1, 1), params.domain_size - 1.0);
    return fluence_at(here, params.probes, params.spacing);
}

struct Through {
    float3 transmit;
    float3 inscatter;
};

// Water between t0 and t1 along the view ray `s`: what survives, and what
// the water adds. The light is read where the ray crosses z = 0, the plane
// the cascades know about: read deeper, the banks would be extruded into the
// water and a lamp would have a ghost.
Through through_water(float2 s, float t0, float t1, float length_per_t) {
    Through r;
    r.transmit = exp(-params.extinction.rgb * max(t1 - t0, 0.0) * length_per_t);
    r.inscatter = (1.0 - r.transmit) * water_light(params.camera + s) * params.scatter.rgb;
    return r;
}
```

Rays in the cascades are also attenuated (chapter 10), so the sun and lamps reach
underwater objects correctly tinted. The light field doesn't depend on the camera at
all, so moving the camera below the surface changes nothing about the light, only
the view of it.

## The reflection walk

```slang
// file: shaders/Water.comp.slang
struct Mirrored {
    float3 color;
    float z;
    bool found;
};

// The reflected ray stays in this pixel's column, and its depth at any row
// is exact: row + sy = 2 h D / (D + z). So this is a walk along one column
// looking for the row where the ray crosses what is drawn there.
Mirrored reflect_in_column(float x, float sy, float h, float z_start) {
    float D = params.distance;
    Mirrored r;
    r.color = float3(0, 0, 0);
    r.z = NOTHING;
    r.found = false;
    float direction = h > 0.0 ? -1.0 : 1.0;
    float rows = params.half_view.y * 2.0;
    float previous = z_start;
    for (int i = 1; i < int(rows); i++) {
        float row = sy + direction * float(i);
        float y = row + params.half_view.y;
        if (y < 0.0 || y >= rows) { break; }
        float sum = row + sy;
        if (sum * h <= 0.0) { break; }
        float z = 2.0 * h * D / sum - D;
        float scene = z_at(x, y);
        if (scene >= previous - 1.0 && scene <= z + 1.0) {
            r.color = fetch(x, y);
            r.z = scene;
            r.found = true;
            return r;
        }
        previous = z;
    }
    // Nothing was crossed: the ray left the world. At infinity it reaches row -sy.
    float y = -sy + params.half_view.y;
    if (y >= 0.0 && y < rows && z_at(x, y) >= NOTHING) {
        r.color = fetch(x, y);
    } else {
        r.color = params.sky.rgb;
    }
    return r;
}
```

`scene >= previous - 1 && scene <= z + 1` is the crossing test. The ray's depth was
`previous` at the last row and `z` at this one. If what's drawn here lies in that
range, the ray crossed it.

## Putting it together

```slang
// file: shaders/Water.comp.slang
[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float D = params.distance;
    float2 px = float2(id.xy) + 0.5;
    float2 s = px - params.half_view;
    float4 pixel = color.Load(int3(id.xy, 0));
    float h = params.level - params.camera.y;
    float length_per_t = length(float3(s, D));
    float t_hit = (D + pixel.a) / D;

    float3 result = pixel.rgb;

    // The banks are in the plane z = 0: a pixel is water or not by where its
    // ray crosses that plane, so the pond has no visible side walls.
    float column = params.camera.x + s.x;
    if (column < params.left || column > params.right) {
        output[id.xy] = pixel;
        return;
    }

    // Where the ray meets the surface, if it does.
    bool sees_surface = false;
    float t_w = 0.0;
    float z_w = 0.0;
    float x_w = 0.0;
    if (abs(s.y) > 1e-4) {
        t_w = h / s.y;
        z_w = D * (t_w - 1.0);
        x_w = params.camera.x + s.x * t_w;
        sees_surface = t_w > 0.0 && z_w >= params.z_near && z_w <= params.z_far && t_w < t_hit;
    }

    float wave = sees_surface ? ripple(x_w, z_w) : 0.0;

    // What lies behind the surface along this ray, seen through the water.
    float bend = sees_surface ? wave * 1.5 : 0.0;
    float3 behind = fetch(px.x + bend, px.y);
    float2 interval = slab_interval(s, h, t_hit);
    if (interval.y > interval.x) {
        Through w = through_water(s, interval.x, interval.y, length_per_t);
        behind = behind * w.transmit + w.inscatter;
    }
    result = behind;

    if (sees_surface) {
        Mirrored m = reflect_in_column(px.x + wave, s.y, h, z_w);
        float3 reflected = m.color;
        float cosine = abs(s.y) / length_per_t;
        float fresnel;
        if (s.y > 0.0) {
            // From above: Schlick, for water's 0.02 at normal incidence.
            fresnel = 0.02 + 0.98 * pow(1.0 - cosine, 5.0);
        } else {
            // From below, past 48.6 degrees off the normal nothing gets out.
            float sine = sqrt(1.0 - cosine * cosine) * 1.333;
            fresnel = sine >= 1.0 ? 1.0 : 0.02 + 0.98 * pow(1.0 - sqrt(1.0 - sine * sine), 5.0);
            // ...and what is mirrored instead never leaves the water.
            float end = (D + min(m.z, params.z_far)) / D;
            Through w = through_water(s, interval.x, end, length_per_t);
            reflected = (m.found ? reflected : float3(0, 0, 0)) * w.transmit + w.inscatter;
        }
        result = lerp(behind, reflected, fresnel);
    }
```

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

```slang
// file: shaders/Water.comp.slang
    // The front of the slab stops at the surface: that edge is one row of the
    // picture, moved a little by the ripples. It is drawn over everything
    // behind the front, so it runs unbroken from bank to bank.
    if (params.waterline.a > 0.0 && D + params.z_near > 0.0 && pixel.a > params.z_near) {
        float edge = h * D / (D + params.z_near) + swell(column) * 0.7;
        if (abs(s.y - edge) <= params.waterline.a * 0.5) {
            result = (water_light(params.camera + s) + params.sky.rgb) * params.waterline.rgb;
        }
    }
    output[id.xy] = float4(result, pixel.a);
}
```

The line is moved by `swell`, the long waves alone. The first version used the full
`ripple`, whose high frequencies are comparable to a pixel, and the line had notches
in it. It's drawn in front of everything behind the slab's front, so that it runs
unbroken across the pond. `WaterBody.line` sets it: rgb multiplies the light there,
and alpha is the thickness in final pixels, with 0 meaning no line.

## The pass

```lilac
// file: src/Render/water.lilac
using Standard
using SDL.C
using Gpu
using Shaders

/// One slab of water over `color`, from above, at the surface or below it.
WaterPass: structure {
    private {
        program: ref Program
        output: Texture
    }

    new: function (tools: Tools) WaterPass => WaterPass {
        program = ref tools.library.compute("Water.comp")
        output = tools.target(SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, FINAL_W, FINAL_H)
    }

    run: function (self, frame: ref Frame) nothing {
        body: WaterBody = frame.water
        frame.bind_camera(ref self.program)
        frame.bind_light_field(ref self.program)
        self.program.set[Float32]("left", body.left)
        self.program.set[Float32]("right", body.right)
        self.program.set[Float32]("level", body.level)
        self.program.set[Float32]("z_near", body.z_near)
        self.program.set[Float32]("z_far", body.z_far)
        self.program.set[Float32]("time", frame.view.time)
        self.program.set[Vec4]("extinction", body.extinction)
        self.program.set[Vec4]("scatter", body.scatter)
        self.program.set[Vec4]("waterline", body.line)
        self.program.set[Vec4]("sky", frame.lighting.horizon)
        frame.read(ref self.program, "color")
        self.program.image("output", self.output)
        self.program.dispatch(ref frame.cmd, self.output.width, self.output.height)
        frame.board.publish("color", self.output)
    }
}
```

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
