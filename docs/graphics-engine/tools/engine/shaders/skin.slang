// Skeletal animation moves a small proxy mesh. The curves never move: each
// fragment gets its rest-pose position by interpolation and tests that
// against the unchanged outline, so a bent limb costs the same as a straight
// one and its edges stay sharp.
struct SkinVertex {
    float2 rest;        // where this vertex is in the shape's own space
    uint bone_a;
    uint bone_b;
    float weight_b;     // bone_a gets the rest
    float z;            // added to the character's z: parallax per point
};

struct BonePose {
    float2 axis_x;      // rest space to world
    float2 axis_y;
    float2 translate;
};

StructuredBuffer<SkinVertex> skin;
StructuredBuffer<BonePose> bones;

struct Skinned {
    float2 rest;
    float2 world;
    float2 axis_x;
    float2 axis_y;
    float z;
};

Skinned skin_vertex(uint vertex, uint first_vertex, uint first_bone) {
    SkinVertex v = skin[first_vertex + vertex];
    BonePose a = bones[first_bone + v.bone_a];
    BonePose b = bones[first_bone + v.bone_b];
    float wb = v.weight_b;
    float wa = 1.0 - wb;
    Skinned s;
    s.rest = v.rest;
    s.axis_x = a.axis_x * wa + b.axis_x * wb;
    s.axis_y = a.axis_y * wa + b.axis_y * wb;
    s.world = s.axis_x * v.rest.x + s.axis_y * v.rest.y + a.translate * wa + b.translate * wb;
    s.z = v.z;
    return s;
}
