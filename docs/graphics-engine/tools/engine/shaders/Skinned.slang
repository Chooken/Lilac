// One animated character into the G-buffer.
import engine;
import gbuffer_fragment;
import sprite_vertex;
import skin;

struct SkinnedParams {
    float2 camera;
    float2 half_view;
    float distance;
    float z_near;
    float z_far;
    uint first_vertex;
    uint first_bone;
    uint shape;
    uint material;
    uint flags;
    float z0;
    float4 color;
};

ConstantBuffer<SkinnedParams> params;

[shader("vertex")]
VsOut vs_main(uint vertex : SV_VertexID) {
    Skinned s = skin_vertex(vertex, params.first_vertex, params.first_bone);
    float z = params.z0 + s.z;

    VsOut o;
    o.clip = pinhole(s.world, z, params.camera, params.half_view, params.distance, params.z_near, params.z_far);
    o.local = s.rest;
    o.shape = params.shape;
    o.material = params.material;
    o.tangent = float3(normalize(s.axis_x), 0.0);
    o.bitangent = float3(normalize(s.axis_y), 0.0);
    o.flags = params.flags;
    o.z = z;
    o.color = params.color;
    o.pixels_per_unit = length(s.axis_x) * params.distance / (params.distance + z);
    return o;
}

[shader("fragment")]
GBuffer fs_main(VsOut input) {
    return write_gbuffer(input);
}
