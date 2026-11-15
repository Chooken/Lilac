// HDR to the screen's bytes: bloom, a filmic curve, and dither so the low
// resolution's big flat pixels do not band.
import engine;

struct TonemapParams {
    float2 size;
    float exposure;
    float bloom_amount;
    float saturation;
};

ConstantBuffer<TonemapParams> params;
Sampler2D<float4> color;
[Linear] Sampler2D<float4> bloom;
[format("rgba8")] RWTexture2D<float4> output;

float3 filmic(float3 x) {
    // Narkowicz's fit of the ACES curve.
    return saturate((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14));
}

float ign(float2 p) {
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float3 c = color.Load(int3(id.xy, 0)).rgb;
    c += bloom.SampleLevel((float2(id.xy) + 0.5) / params.size, 0).rgb * params.bloom_amount;
    c = lerp(float3(dot(c, float3(0.3, 0.59, 0.11))), c, params.saturation);
    c = filmic(max(c, 0.0) * params.exposure);
    c = pow(c, 1.0 / 2.2);
    c += (ign(float2(id.xy)) - 0.5) / 255.0;
    output[id.xy] = float4(c, 1.0);
}
