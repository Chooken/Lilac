// S-times shaded pixels down to the final size, over the background. Alpha keeps one
// z for the fog and the water: the farthest drawn one, so a silhouette's
// blended pixel is treated as what is behind it and never shows through
// water it should be under.
import engine;

struct ResolveParams {
    int scale;
};

ConstantBuffer<ResolveParams> params;
Sampler2D<float4> shaded;
Sampler2D<float4> light;
Sampler2D<float4> background;
[format("rgba16f")] RWTexture2D<float4> output;

static const float NOTHING = 60000.0;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float4 sum = 0;
    float farthest = -NOTHING;
    for (int y = 0; y < params.scale; y++) {
        for (int x = 0; x < params.scale; x++) {
            int3 at = int3(int2(id.xy) * params.scale + int2(x, y), 0);
            float4 one = shaded.Load(at);
            sum += one;
            if (one.a > 0.5) {
                farthest = max(farthest, light.Load(at).a);
            }
        }
    }
    float samples = float(params.scale * params.scale);
    float coverage = sum.a / samples;
    float3 color = sum.rgb / samples + background.Load(int3(id.xy, 0)).rgb * (1.0 - coverage);
    output[id.xy] = float4(color, coverage > 0.0 ? farthest : NOTHING);
}
