// A chain of half-size copies, each a small tent of the last.
import engine;

struct BloomParams {
    float2 source_size;
};

ConstantBuffer<BloomParams> params;
[Linear] Sampler2D<float4> source;
[format("rgba16f")] RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float2 uv = (float2(id.xy) * 2.0 + 1.0) / params.source_size;
    float2 p = 1.0 / params.source_size;
    float3 c = source.SampleLevel(uv + float2(-p.x, -p.y), 0).rgb
             + source.SampleLevel(uv + float2(p.x, -p.y), 0).rgb
             + source.SampleLevel(uv + float2(-p.x, p.y), 0).rgb
             + source.SampleLevel(uv + float2(p.x, p.y), 0).rgb;
    output[id.xy] = float4(c * 0.25, 1.0);
}
