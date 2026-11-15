//# params
// Deferred shading, per S-times pixel. Solid surfaces take their light from
// the nearest air and let it fade inwards, which is both the edge light and
// the subsurface look; everything else reads the cascades where it stands.
import engine;
import material;
import rc;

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
[Linear] Sampler2D<float> sun;
Sampler2D<float2> air;

[format("rgba16f")] RWTexture2D<float4> output;

//# main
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

    //# style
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
