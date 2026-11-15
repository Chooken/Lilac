// Back up the chain: this level plus a tent of the smaller one.
import engine;

struct BloomUpParams {
    float2 size;
    float radius;
};

ConstantBuffer<BloomUpParams> params;
Sampler2D<float4> current;
[Linear] Sampler2D<float4> smaller;
[format("rgba16f")] RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float2 uv = (float2(id.xy) + 0.5) / params.size;
    float2 p = params.radius / params.size;
    float3 blurred = smaller.SampleLevel(uv + float2(-p.x, 0), 0).rgb
                   + smaller.SampleLevel(uv + float2(p.x, 0), 0).rgb
                   + smaller.SampleLevel(uv + float2(0, -p.y), 0).rgb
                   + smaller.SampleLevel(uv + float2(0, p.y), 0).rgb;
    float3 c = current.Load(int3(id.xy, 0)).rgb + blurred * 0.25;
    output[id.xy] = float4(c, 1.0);
}
