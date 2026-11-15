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

```slang
// file: shaders/BakeNormals.slang
// Bakes one shape's normals: a height from the distance to its edge, shaped
// by a profile, with detail noise on top.
import engine;

struct BakeParams {
    int2 atlas_min;         // the shape's rectangle in the atlas
    float2 local_min;       // local coordinate of texel (0, 0)'s corner
    float2 local_per_texel;
    uint first_curve;
    uint curve_count;
    int profile;            // 0 round, 1 chisel, 2 bevel, 3 ridge
    float radius;           // how far in the profile reaches, in local units
    float strength;
    float noise_scale;      // detail: features per local unit
    float noise_strength;
};

ConstantBuffer<BakeParams> params;

struct Curve {
    float2 p0;
    float2 p1;
    float2 p2;
};

StructuredBuffer<Curve> curves;
[format("rgba8")] RWTexture2D<float4> output;

uint root_code(float y1, float y2, float y3) {
    uint shift = (y1 < 0.0 ? 1u : 0u) | (y2 < 0.0 ? 2u : 0u) | (y3 < 0.0 ? 4u : 0u);
    return (0x2E74u >> shift) & 0x0101u;
}

float2 solve_horizontal(float2 p1, float2 p2, float2 p3) {
    float2 a = p1 - p2 * 2.0 + p3;
    float2 b = p1 - p2;
    float t1, t2;
    if (abs(a.y) < 1.0 / 65536.0) {
        t1 = p1.y * 0.5 / b.y;
        t2 = t1;
    } else {
        float d = sqrt(max(b.y * b.y - a.y * p1.y, 0.0));
        float ra = 1.0 / a.y;
        t1 = (b.y - d) * ra;
        t2 = (b.y + d) * ra;
    }
    return float2((a.x * t1 - b.x * 2.0) * t1 + p1.x, (a.x * t2 - b.x * 2.0) * t2 + p1.x);
}

// The closest point of a quadratic to `p`: Inigo Quilez's closed form, with
// straight curves (no curvature) handled as segments.
float2 closest_on(Curve c, float2 p) {
    float2 a = c.p1 - c.p0;
    float2 b = c.p0 - 2.0 * c.p1 + c.p2;
    float2 d = c.p0 - p;
    if (dot(b, b) < 1e-5) {
        float2 line = c.p2 - c.p0;
        float t = saturate(dot(p - c.p0, line) / max(dot(line, line), 1e-6));
        return c.p0 + line * t;
    }
    float kk = 1.0 / dot(b, b);
    float kx = kk * dot(a, b);
    float ky = kk * (2.0 * dot(a, a) + dot(d, b)) / 3.0;
    float kz = kk * dot(d, a);
    float q0 = ky - kx * kx;
    float q1 = kx * (2.0 * kx * kx - 3.0 * ky) + kz;
    float h = q1 * q1 + 4.0 * q0 * q0 * q0;
    float2 c2 = a * 2.0;
    float t;
    if (h >= 0.0) {
        h = sqrt(h);
        float2 x = (float2(h, -h) - q1) * 0.5;
        float2 uv = sign(x) * pow(abs(x), float2(1.0 / 3.0, 1.0 / 3.0));
        t = saturate(uv.x + uv.y - kx);
    } else {
        float z = sqrt(-q0);
        float v = acos(q1 / (q0 * z * 2.0)) / 3.0;
        float m = cos(v);
        float n = sin(v) * 1.732050808;
        float t0 = saturate((m + m) * z - kx);
        float t1 = saturate((-n - m) * z - kx);
        float2 e0 = d + (c2 + b * t0) * t0;
        float2 e1 = d + (c2 + b * t1) * t1;
        t = dot(e0, e0) < dot(e1, e1) ? t0 : t1;
    }
    return c.p0 + (c2 + b * t) * t;
}

float hash(float2 p) {
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float value_noise(float2 p) {
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1, 0)), u.x), lerp(hash(i + float2(0, 1)), hash(i + float2(1, 1)), u.x), u.y);
}

float detail(float2 p) {
    return value_noise(p) * 0.6 + value_noise(p * 2.13) * 0.3 + value_noise(p * 4.37) * 0.1;
}
```

A profile is a function from the distance to the *slope* of the height. Slope is
what's needed for a normal, so there's no need to differentiate anything
numerically.

```slang
// file: shaders/BakeNormals.slang
// d: distance in from the edge. Returns the height's slope along d.
float profile_slope(float d) {
    float t = saturate(d / params.radius);
    if (params.profile == 1) {            // chisel: flat slope to the centre
        return t < 1.0 ? 1.0 : 0.0;
    } else if (params.profile == 2) {     // bevel: a narrow rim, then flat
        return t < 0.35 ? 1.4 : 0.0;
    } else if (params.profile == 3) {     // ridge: up, then down
        return t < 0.5 ? 1.0 : (t < 1.0 ? -1.0 : 0.0);
    }
    float inverse = 1.0 - t;              // round: a quarter circle
    return inverse / max(sqrt(1.0 - inverse * inverse), 0.15);
}
```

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

```slang
// file: shaders/BakeNormals.slang
[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float2 p = params.local_min + (float2(id.xy) + 0.5) * params.local_per_texel;
    float best = 1e20;
    float2 nearest = p;
    int winding = 0;
    for (uint i = 0; i < params.curve_count; i++) {
        Curve c = curves[params.first_curve + i];
        float2 q = closest_on(c, p);
        float d2 = dot(q - p, q - p);
        if (d2 < best) {
            best = d2;
            nearest = q;
        }
        uint code = root_code(c.p0.y - p.y, c.p1.y - p.y, c.p2.y - p.y);
        if (code != 0u) {
            float2 x = solve_horizontal(c.p0 - p, c.p1 - p, c.p2 - p);
            if ((code & 1u) != 0u && x.x > 0.0) { winding += 1; }
            if (code > 1u && x.y > 0.0) { winding -= 1; }
        }
    }
    float d = sqrt(best);
    float2 inward = d > 1e-5 ? (p - nearest) / d : float2(0, 0);
    if (winding == 0) {
        inward = -inward;    // outside: only ever seen through a filter
    }
    float slope = profile_slope(d) * params.strength;
    float2 height_gradient = inward * slope;

    float2 at = p * params.noise_scale;
    float nx = detail(at + float2(0.5, 0.0)) - detail(at - float2(0.5, 0.0));
    float ny = detail(at + float2(0.0, 0.5)) - detail(at - float2(0.0, 0.5));
    height_gradient += float2(nx, ny) * params.noise_strength;

    float3 n = normalize(float3(-height_gradient, 1.0));
    output[id.xy + params.atlas_min] = float4(n.xy * 0.5 + 0.5, saturate(d / 16.0), 1.0);
}
```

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
