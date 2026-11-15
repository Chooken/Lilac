// Fog along each view ray, in slices through z. Light comes from the sun
// visibility and the cascades at the slice's own world position, so shafts
// follow the same occluders as everything else and parallax with depth.
import engine;
import rc;

struct FogParams {
    float2 camera;
    float2 half_view;
    float2 domain_origin;
    float2 domain_size;
    float2 probes;
    float spacing;
    float distance;
    float density;
    float height_scale;     // pixels for the density to fall to 1/e going up
    float base_height;      // world y where the density is `density`
    float z_start;
    float z_end;
    float phase;            // the share of the light scattered towards the camera
    float time;
    float water_left;
    float water_right;
    float water_level;
    float water_z_near;
    float water_z_far;
    float4 sun_color;
    float4 ambient;
};

ConstantBuffer<FogParams> params;
Sampler2D<float4> color;
[Linear] Sampler2D<float> sun;
[format("rgba16f")] RWTexture2D<float4> output;

static const int STEPS = 16;

float hash(float2 p) {
    return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453);
}

float noise(float2 p) {
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1, 0)), u.x), lerp(hash(i + float2(0, 1)), hash(i + float2(1, 1)), u.x), u.y);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float4 pixel = color.Load(int3(id.xy, 0));
    float2 screen = float2(id.xy) + 0.5 - params.half_view;
    float end = min(pixel.a, params.z_end);
    float dz = max(end - params.z_start, 0.0) / float(STEPS);
    float stretch = sqrt(1.0 + dot(screen, screen) / (params.distance * params.distance));

    float3 transmittance = float3(1, 1, 1);
    float3 inscatter = float3(0, 0, 0);
    for (int i = 0; i < STEPS; i++) {
        float z = params.z_start + (float(i) + 0.5) * dz;
        float w = (params.distance + z) / params.distance;
        float2 world = params.camera + screen * w;
        float2 here = world - params.domain_origin;

        float height = params.base_height - world.y;
        float wisps = 0.6 + 0.8 * noise(world * 0.02 + float2(params.time * 0.05, z * 0.004));
        float sigma = params.density * wisps * exp(-max(height, 0.0) / params.height_scale);
        if (world.y > params.water_level && world.x > params.water_left && world.x < params.water_right
            && z > params.water_z_near && z < params.water_z_far) {
            sigma = 0.0;    // Water.comp's job
        }
        float tr = exp(-sigma * dz * stretch);

        float3 light = params.ambient.rgb;
        if (all(here >= 0.0) && all(here < params.domain_size)) {
            float shaft = sun.SampleLevel(here / params.domain_size, 0).r;
            light += params.sun_color.rgb * shaft + fluence_at(here, params.probes, params.spacing);
        } else {
            light += params.sun_color.rgb;
        }
        inscatter += transmittance * (1.0 - tr) * light * params.phase;
        transmittance *= tr;
    }
    output[id.xy] = float4(pixel.rgb * transmittance + inscatter, pixel.a);
}
