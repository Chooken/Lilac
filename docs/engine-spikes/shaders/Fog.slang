import engine;

[Linear] Sampler2D cascade0;
RWTexture2D<float4> output;
[Default(0.0009)] uniform float density;
[Default(0.5)] uniform float phase;
ConstantBuffer<Camera> camera;
Sampler2D unused_texture;
RWTexture2D<float4> read_only_image;
StructuredBuffer<float4> lights;
RWStructuredBuffer<uint> counters;

[shader("compute")]
[numthreads(8, 4, 1)]
void fog(uint3 id : SV_DispatchThreadID) {
    float2 uv = float2(id.xy) / 64.0 + camera.position;
    float4 c = cascade0.SampleLevel(uv, 0.0) * density + phase;
    c += read_only_image[id.xy] + lights[id.x];
    InterlockedAdd(counters[0], 1);
    output[id.xy] = c;
}
