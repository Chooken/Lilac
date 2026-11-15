//# params
// One radiance cascade: trace this level's intervals, merge the level above.
// Direction-first atlas: tiles_per_axis^2 tiles, one per direction, each
// holding one texel per probe.
import engine;

struct CascadeParams {
    int2 domain;            // the scene's size in pixels
    int2 probes;            // probes per axis in this cascade
    int tiles_per_axis;     // 2 << level
    int is_top;             // nothing above: use the sky
    float spacing;          // pixels between this level's probes
    float interval_start;   // where this level's rays start
    float interval_end;     // ... and end (the upper level's start)
    float4 sky;
    float water_left;       // the water, in domain pixels
    float water_right;
    float water_level;
    float4 water_extinction;
};

ConstantBuffer<CascadeParams> params;
Sampler2D<float4> scene;
Sampler2D<float> sdf;
Sampler2D<float4> upper;
[format("rgba16f")] RWTexture2D<float4> output;

static const float TAU = 6.283185307;

//# water
// The length of the segment a..b inside the water.
float submerged(float2 a, float2 b) {
    float2 d = b - a;
    float t0 = 0.0, t1 = 1.0;
    if (abs(d.y) < 1e-5) {
        if (a.y <= params.water_level) { return 0.0; }
    } else {
        float t = (params.water_level - a.y) / d.y;
        if (d.y > 0.0) { t0 = max(t0, t); } else { t1 = min(t1, t); }
    }
    if (abs(d.x) < 1e-5) {
        if (a.x <= params.water_left || a.x >= params.water_right) { return 0.0; }
    } else {
        float tl = (params.water_left - a.x) / d.x;
        float tr = (params.water_right - a.x) / d.x;
        t0 = max(t0, min(tl, tr));
        t1 = min(t1, max(tl, tr));
    }
    return max(t1 - t0, 0.0) * length(d);
}

//# trace
struct Traced {
    float3 radiance;    // what it hit, attenuated by the water it crossed
    float3 transmit;    // what is left of light coming from beyond
    bool open;          // nothing in the way
};

Traced trace(float2 from, float2 to) {
    Traced r;
    r.radiance = float3(0, 0, 0);
    r.transmit = float3(1, 1, 1);
    r.open = true;
    float2 delta = to - from;
    float span = length(delta);
    if (span < 1e-3) { return r; }
    float2 dir = delta / span;
    float t = 0.0;
    float end = span;
    bool hit = false;
    int2 hit_texel = int2(0, 0);
    for (int i = 0; i < 32 && t < span; i++) {
        float2 p = from + dir * t;
        int2 texel = int2(floor(p));
        if (any(texel < 0) || any(texel >= params.domain)) { break; }
        float d = sdf.Load(int3(texel, 0));
        if (d < 1.0) {
            if (scene.Load(int3(texel, 0)).a > 0.5) {
                hit = true;
                hit_texel = texel;
                end = t;
                break;
            }
            d = 1.0;
        }
        t += d;
    }
    float3 attenuation = exp(-params.water_extinction.rgb * submerged(from, from + dir * end));
    r.transmit = attenuation;
    if (hit) {
        r.radiance = scene.Load(int3(hit_texel, 0)).rgb * attenuation;
        r.open = false;
    }
    return r;
}

//# merge
// The upper level's radiance at probe q for one lower direction: the mean
// of its four children.
float3 upper_radiance(int2 q, int direction) {
    int upper_tiles = params.tiles_per_axis * 2;
    int2 upper_probes = max(params.probes / 2, int2(1, 1));
    q = clamp(q, int2(0, 0), upper_probes - 1);
    float3 sum = 0;
    for (int child = 0; child < 4; child++) {
        int index = direction * 4 + child;
        int2 tile = int2(index % upper_tiles, index / upper_tiles);
        sum += upper.Load(int3(tile * upper_probes + q, 0)).rgb;
    }
    return sum * 0.25;
}

//# main
[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    int2 tile = int2(id.xy) / params.probes;
    int2 probe = int2(id.xy) % params.probes;
    int tiles = params.tiles_per_axis;
    int direction = tile.x + tile.y * tiles;

    float angle = (direction + 0.5) * TAU / float(tiles * tiles);
    float2 dir = float2(cos(angle), sin(angle));
    float2 origin = (float2(probe) + 0.5) * params.spacing;
    float2 start = origin + dir * params.interval_start;

    if (params.is_top != 0) {
        Traced hit = trace(start, origin + dir * params.interval_end);
        float3 sky = params.sky.rgb * max(0.0, -dir.y * 0.8 + 0.2);
        output[id.xy] = float4(hit.radiance + (hit.open ? hit.transmit * sky : float3(0, 0, 0)), 1.0);
        return;
    }

    // The bilinear fix: one ray to each of the four upper probes around this
    // one, so light is never carried across a wall by the interpolation.
    float upper_spacing = params.spacing * 2.0;
    float2 g = origin / upper_spacing - 0.5;
    int2 base = int2(floor(g));
    float2 f = g - float2(base);
    float3 sum = 0;
    for (int k = 0; k < 4; k++) {
        int2 corner = int2(k & 1, k >> 1);
        int2 q = base + corner;
        float2 q_position = (float2(q) + 0.5) * upper_spacing;
        Traced hit = trace(start, q_position + dir * params.interval_end);
        float3 light = hit.open ? upper_radiance(q, direction) * hit.transmit : float3(0, 0, 0);
        float wx = corner.x == 0 ? 1.0 - f.x : f.x;
        float wy = corner.y == 0 ? 1.0 - f.y : f.y;
        sum += (hit.radiance + light) * wx * wy;
    }
    output[id.xy] = float4(sum, 1.0);
}
