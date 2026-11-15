// Sun visibility for every air texel of the domain, with a soft penumbra:
// marching the distance field, the closest pass decides how much is blocked.
import engine;

struct SunParams {
    int2 domain;
    float2 direction;       // towards the sun, in the plane, unit length
    float softness;         // larger is sharper
};

ConstantBuffer<SunParams> params;
Sampler2D<float> sdf;
[format("rgba8")] RWTexture2D<float4> output;   // 8 bits is plenty, and it filters everywhere

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float2 from = float2(id.xy) + 0.5;
    float d0 = sdf.Load(int3(id.xy, 0));
    if (d0 < 0.5) {
        output[id.xy] = float4(0, 0, 0, 1);
        return;
    }
    float visible = 1.0;
    float t = 1.0;
    for (int i = 0; i < 32; i++) {
        float2 p = from + params.direction * t;
        int2 texel = int2(floor(p));
        if (any(texel < 0) || any(texel >= params.domain)) { break; }
        float d = sdf.Load(int3(texel, 0));
        if (d < 0.75) {
            visible = 0.0;
            break;
        }
        visible = min(visible, params.softness * d / t);
        t += max(d, 1.0);
    }
    float v = saturate(visible);
    output[id.xy] = float4(v, v, v, 1);
}
