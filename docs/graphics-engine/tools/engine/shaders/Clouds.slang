//# params
// A real volume, seen through the pinhole: a slab of the world z_near..z_far
// filled with noise, marched per pixel, lit by a second march to the sun.
import engine;

struct CloudParams {
    float2 camera;
    float2 half_view;
    float distance;
    float z_near;
    float z_far;
    float deck_y;       // world y of the deck's centre
    float deck_half;    // half its thickness
    float coverage;     // 0: clear, 1: overcast
    float feature;      // noise repeats per world pixel
    float sigma;        // extinction per world pixel at full density
    float time;
    float bands_per_stop;   // light comes in steps, this many per doubling; 0 is smooth
    float layers;           // opacity comes in this many steps; 0 is smooth
    float4 shadow_tint;     // what the cloud's colour is multiplied by when dark...
    float4 light_tint;      // ...and when bright
    float4 sun_direction;
    float4 sun_color;
    float4 ambient;
};

ConstantBuffer<CloudParams> params;
Sampler2D<float4> background;
[Linear] [Repeat] Sampler3D<float4> noise;
[format("rgba16f")] RWTexture2D<float4> output;

static const int VIEW_STEPS = 28;
static const int LIGHT_STEPS = 5;

float density(float3 p) {
    float height = saturate(1.0 - abs(p.y - params.deck_y) / params.deck_half);
    if (height <= 0.0) { return 0.0; }
    float3 uvw = p * params.feature + float3(params.time * 0.002, 0.0, params.time * 0.001);
    float4 n = noise.SampleLevel(uvw, 0);
    float d = n.r - (1.0 - params.coverage) - (1.0 - height) * 0.6;
    d -= (1.0 - n.g) * 0.16 * saturate(1.0 - d * 3.0);
    return saturate(d * 3.0);
}

float henyey_greenstein(float cosine, float g) {
    float gg = g * g;
    return (1.0 - gg) / (12.566 * pow(1.0 + gg - 2.0 * g * cosine, 1.5));
}

//# main
[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float D = params.distance;
    float2 s = float2(id.xy) + 0.5 - params.half_view;
    float3 behind = background.Load(int3(id.xy, 0)).rgb;

    float t0 = (D + params.z_near) / D;
    float t1 = (D + params.z_far) / D;
    float dt = (t1 - t0) / float(VIEW_STEPS);
    float3 along = float3(s, D);
    float per_t = length(along);
    float step_length = dt * per_t;
    along /= per_t;

    // z grows away from the camera in the world; the sun's z points at it.
    float3 to_sun = normalize(float3(params.sun_direction.xy, -params.sun_direction.z));
    float light_step = params.deck_half * 0.5 / float(LIGHT_STEPS);
    float cosine = dot(along, to_sun);
    float phase = lerp(henyey_greenstein(cosine, 0.75), henyey_greenstein(cosine, -0.2), 0.5) * 12.566;

    float3 transmit = float3(1, 1, 1);
    float3 inscatter = float3(0, 0, 0);
    for (int i = 0; i < VIEW_STEPS; i++) {
        float t = t0 + (float(i) + 0.5) * dt;
        float3 p = float3(params.camera + s * t, D * (t - 1.0));
        float d = density(p);
        if (d <= 0.0) { continue; }
        float depth = 0.0;
        for (int k = 0; k < LIGHT_STEPS; k++) {
            depth += density(p + to_sun * light_step * (float(k) + 0.5)) * light_step;
        }
        float tau = params.sigma * depth;
        // Beer's law, with the dark rims a powder of droplets gives.
        float sunlit = exp(-tau) * (1.0 - exp(-tau * 2.0 - 0.2));
        float3 light = params.sun_color.rgb * sunlit * phase + params.ambient.rgb;
        float3 step_transmit = exp(-params.sigma * d * step_length);
        inscatter += transmit * (1.0 - step_transmit) * light;
        transmit *= step_transmit;
        if (transmit.g < 0.01) { break; }
    }
    //# paint
    float opacity = 1.0 - transmit.g;
    if (params.bands_per_stop > 0.0 && opacity > 0.0) {
        // Paint it: one colour per step of light, in a few flat layers.
        float3 own = inscatter / opacity;
        float luma = max(dot(own, float3(0.3, 0.59, 0.11)), 1e-4);
        float level = pow(2.0, round(log2(luma) * params.bands_per_stop) / params.bands_per_stop);
        own *= (level / luma) * lerp(params.shadow_tint.rgb, params.light_tint.rgb, smoothstep(0.35, 1.2, level));
        float shown = params.layers > 0.0 ? round(opacity * params.layers) / params.layers : opacity;
        output[id.xy] = float4(lerp(behind, own, shown), 1.0);
        return;
    }
    output[id.xy] = float4(behind * transmit + inscatter, 1.0);
}
