// Jump flood, first step. Solid texels (or, inverted, air texels) name
// themselves; the rest name nothing.
import engine;

struct JfaSeedParams {
    int invert;
};

ConstantBuffer<JfaSeedParams> params;
Sampler2D<float4> mask;
[format("rg32f")] RWTexture2D<float2> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    bool solid = mask.Load(int3(id.xy, 0)).a > 0.5;
    bool seed = params.invert != 0 ? !solid : solid;
    output[id.xy] = seed ? float2(id.xy) + 0.5 : float2(-1e6, -1e6);
}
