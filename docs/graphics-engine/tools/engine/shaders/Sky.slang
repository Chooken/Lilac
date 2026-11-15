// The sky behind everything. Rays leave the camera through the screen.
import engine;

struct SkyParams {
    float2 half_view;
    float distance;
    float4 sun_direction;
    float4 sun_color;
    float4 zenith;
    float4 horizon;
};

ConstantBuffer<SkyParams> params;
[format("rgba16f")] RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float2 screen = float2(id.xy) + 0.5 - params.half_view;
    float3 ray = normalize(float3(screen, params.distance));
    // Height on screen, 0 at the bottom edge and 1 at the top.
    float up = saturate(0.5 - screen.y / (params.half_view.y * 2.0));
    float3 color = lerp(params.horizon.rgb, params.zenith.rgb, pow(up, 0.7));

    // The sun sits in front of the camera, whichever way it lights surfaces.
    float3 toward = normalize(float3(params.sun_direction.xy * 0.18, 1.0));
    float c = max(dot(ray, toward), 0.0);
    color += params.sun_color.rgb * (pow(c, 14000.0) * 30.0 + pow(c, 600.0) * 0.15);
    output[id.xy] = float4(color, 1.0);
}
