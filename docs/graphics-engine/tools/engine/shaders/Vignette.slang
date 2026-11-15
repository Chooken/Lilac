// A game's own pass: darkens the corners of `color`.
import engine;

struct VignetteParams {
    float2 half_view;
    float strength;
};

ConstantBuffer<VignetteParams> params;
Sampler2D<float4> color;
[format("rgba16f")] RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float4 pixel = color.Load(int3(id.xy, 0));
    float2 from_centre = (float2(id.xy) + 0.5 - params.half_view) / params.half_view;
    float fall = saturate(1.0 - dot(from_centre, from_centre) * 0.5 * params.strength);
    output[id.xy] = float4(pixel.rgb * fall, pixel.a);
}
