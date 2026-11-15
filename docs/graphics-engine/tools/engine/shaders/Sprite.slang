// Static and rigid shapes: one quad per instance.
import engine;
import gbuffer_fragment;
import sprite_vertex;

struct CameraParams {
    float2 camera;      // the world point at the screen's centre
    float2 half_view;   // half the view, in final pixels
    float distance;     // D, the camera's distance from z = 0
    float z_near;
    float z_far;
};

ConstantBuffer<CameraParams> params;
StructuredBuffer<Instance> instances;

[shader("vertex")]
VsOut vs_main(uint vertex : SV_VertexID, uint instance : SV_InstanceID) {
    Instance item = instances[instance];
    float2 local = corner_of(vertex) * (item.bounds_max - item.bounds_min) + item.bounds_min;
    float2 world = item.axis_x * local.x + item.axis_y * local.y + item.translate;
    float z = item.z0 + item.z_per_x * local.x + item.z_per_y * local.y;

    VsOut o;
    o.clip = pinhole(world, z, params.camera, params.half_view, params.distance, params.z_near, params.z_far);
    o.local = local;
    o.shape = item.shape;
    o.material = item.material;
    o.tangent = normalize(float3(item.axis_x, item.z_per_x));
    o.bitangent = normalize(float3(item.axis_y, item.z_per_y));
    o.flags = item.flags;
    o.z = z;
    o.color = item.color;
    o.pixels_per_unit = length(float3(item.axis_x, item.z_per_x)) * params.distance / (params.distance + z);
    return o;
}

[shader("fragment")]
GBuffer fs_main(VsOut input) {
    return write_gbuffer(input);
}
