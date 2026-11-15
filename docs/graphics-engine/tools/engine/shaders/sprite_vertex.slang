// What the vertex shaders agree on.
struct Instance {
    float2 axis_x;      // world per local x
    float2 axis_y;      // world per local y
    float2 translate;
    float2 bounds_min;  // the part of local space the quad covers
    float2 bounds_max;
    float z0;           // z at the local origin
    float z_per_x;      // z per local x: a slope makes the sprite a facet
    float z_per_y;
    uint shape;
    uint material;
    uint flags;
    float4 color;
};

struct VsOut {
    float4 clip : SV_Position;
    float2 local : TEXCOORD0;
    nointerpolation uint shape : TEXCOORD1;
    nointerpolation uint material : TEXCOORD2;
    float3 tangent : TEXCOORD3;
    float3 bitangent : TEXCOORD4;
    nointerpolation uint flags : TEXCOORD5;
    float z : TEXCOORD6;
    float4 color : TEXCOORD7;
    float pixels_per_unit : TEXCOORD8;     // final pixels per local unit
};

// Two triangles from six vertex indices; no vertex buffer.
float2 corner_of(uint vertex) {
    uint corner = ((0x1Au >> vertex) & 1u) | (((0x34u >> vertex) & 1u) << 1);
    return float2(corner & 1u, corner >> 1u);
}

// The pinhole camera. Everything parallaxes because x and y are divided by
// w = (D + z) / D; a sloped sprite gets perspective-correct curves for free.
float4 pinhole(float2 world, float z, float2 camera, float2 half_view, float distance, float z_near, float z_far) {
    float view = distance + z;
    float near_view = distance + z_near;
    float far_view = distance + z_far;
    return float4(
        (world.x - camera.x) / half_view.x,
        -(world.y - camera.y) / half_view.y,
        far_view * (view - near_view) / ((far_view - near_view) * distance),
        view / distance
    );
}
