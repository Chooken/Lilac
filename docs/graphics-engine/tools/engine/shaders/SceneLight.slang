// What rays see when they hit something: its emission, plus last frame's
// light bounced off it (read at the nearest air, since inside is dark).
import engine;
import rc;

struct SceneLightParams {
    float2 probes;
    float spacing;
    float bounce;
};

ConstantBuffer<SceneLightParams> params;
Sampler2D<float4> emission;
Sampler2D<float4> albedo;
Sampler2D<float2> air;
[format("rgba16f")] RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float4 e = emission.Load(int3(id.xy, 0));
    float3 radiance = e.rgb;
    if (e.a > 0.5) {
        float2 here = float2(id.xy) + 0.5;
        float2 nearest = air.Load(int3(id.xy, 0)).xy;
        float3 bounced = fluence_at(nearest, params.probes, params.spacing);
        radiance += albedo.Load(int3(id.xy, 0)).rgb * bounced * params.bounce;
    }
    output[id.xy] = float4(radiance, e.a);
}
