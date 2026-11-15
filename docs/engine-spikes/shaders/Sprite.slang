import engine;

ConstantBuffer<Camera> camera;          // both stages
StructuredBuffer<float4> instances;     // vertex
[Linear] Sampler2D normals;             // fragment
StructuredBuffer<float4> materials;     // fragment
Sampler2D shared_tex;                   // both
StructuredBuffer<float4> shared_buf;    // both
uniform float4 tint;                    // fragment, loose
uniform float2 offset;                  // vertex, loose

struct Varyings {
    float4 clip : SV_Position;
    float2 local : LOCAL;
    nointerpolation uint shape : SHAPE;
};

[shader("vertex")]
[Cull("none")]
Varyings vertex(uint corner : SV_VertexID, uint instance : SV_InstanceID) {
    Varyings o;
    float4 i = instances[instance] + shared_buf[corner] + shared_tex.SampleLevel(float2(0.5), 0.0);
    o.clip = float4(i.xy + camera.position + offset, 0.0, 1.0);
    o.local = float2(corner & 1, corner >> 1);
    o.shape = instance;
    return o;
}

[shader("fragment")]
[Blend("alpha")]
float4 fragment(Varyings input) : SV_Target {
    return normals.Sample(input.local) * materials[input.shape] * tint * camera.zoom
        + shared_buf[input.shape] + shared_tex.Sample(input.local);
}
