// The smoke program's shaders: one file, three entry points. The bindings
// are SDL_GPU's SPIR-V sets, written by hand here; the engine assigns them
// itself (docs/engine-plan.md, step 1).

// Compute: set 0 holds what is read, set 1 what is written.
[[vk::binding(0, 0)]] StructuredBuffer<float> input;
[[vk::binding(0, 1)]] RWStructuredBuffer<float> output;

[shader("compute")]
[numthreads(64, 1, 1)]
void double_values(uint3 id : SV_DispatchThreadID) {
    output[id.x] = input[id.x] * 2.0;
}

// Fragment: set 2 holds sampled textures, set 3 uniform buffers.
struct Tint {
    float4 color;
};
[[vk::binding(0, 2)]] Sampler2D image;
[[vk::binding(0, 3)]] ConstantBuffer<Tint> tint;

struct Vertex {
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

// One triangle covering the target, from the vertex index alone.
[shader("vertex")]
Vertex cover(uint index : SV_VertexID) {
    float2 uv = float2((index << 1) & 2, index & 2);
    Vertex out;
    out.position = float4(uv * 2.0 - 1.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

[shader("fragment")]
float4 paint(Vertex v) : SV_Target {
    return image.Sample(v.uv) * tint.color;
}
