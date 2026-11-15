//# params
// A slab of water seen through a pinhole. The whole effect is one piece of
// geometry: where each view ray enters and leaves the slab. Above, at or
// below the surface, the same code runs, so a camera at the waterline splits
// the screen at the horizon with no special case.
import engine;
import rc;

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
[format("rgba16f")] RWTexture2D<float4> output;

static const float NOTHING = 50000.0;   // Resolve leaves 60000 where only the sky is

//# surface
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

//# through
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

//# mirror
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

//# main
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

    //# line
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
