// One animated character into the light domain.
import engine;
import occluder_fragment;
import sprite_vertex;
import skin;

struct SkinnedOccluderParams {
    float2 domain_origin;
    float2 domain_size;
    uint first_vertex;
    uint first_bone;
    uint shape;
    uint material;
    float4 color;
};

ConstantBuffer<SkinnedOccluderParams> params;

[shader("vertex")]
VsOut vs_main(uint vertex : SV_VertexID) {
    Skinned s = skin_vertex(vertex, params.first_vertex, params.first_bone);
    float2 uv = (s.world - params.domain_origin) / params.domain_size;

    VsOut o;
    o.clip = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.5, 1.0);
    o.local = s.rest;
    o.shape = params.shape;
    o.material = params.material;
    o.tangent = float3(1, 0, 0);
    o.bitangent = float3(0, 1, 0);
    o.flags = 1;
    o.z = 0;
    o.color = params.color;
    o.pixels_per_unit = 1.0;
    return o;
}

[shader("fragment")]
Occluder fs_main(VsOut input) {
    return write_occluder(input);
}
