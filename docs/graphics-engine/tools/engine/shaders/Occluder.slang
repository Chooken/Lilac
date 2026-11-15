// Draws the gameplay slab into the light domain: flat, no parallax.
import engine;
import occluder_fragment;
import sprite_vertex;

struct OccluderParams {
    float2 domain_origin;
    float2 domain_size;
};

ConstantBuffer<OccluderParams> params;
StructuredBuffer<Instance> instances;

[shader("vertex")]
VsOut vs_main(uint vertex : SV_VertexID, uint instance : SV_InstanceID) {
    Instance item = instances[instance];
    float2 local = corner_of(vertex) * (item.bounds_max - item.bounds_min) + item.bounds_min;
    float2 world = item.axis_x * local.x + item.axis_y * local.y + item.translate;
    float2 uv = (world - params.domain_origin) / params.domain_size;

    VsOut o;
    o.clip = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.5, 1.0);
    o.local = local;
    o.shape = item.shape;
    o.material = item.material;
    o.tangent = float3(1, 0, 0);
    o.bitangent = float3(0, 1, 0);
    o.flags = item.flags;
    o.z = 0;
    o.color = item.color;
    o.pixels_per_unit = 1.0;
    return o;
}

[shader("fragment")]
Occluder fs_main(VsOut input) {
    return write_occluder(input);
}
