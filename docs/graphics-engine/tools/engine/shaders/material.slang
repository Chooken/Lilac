// How a surface takes light. Indexed by the instance's `material`.
struct Material {
    float stepped;          // 1: this surface takes the style's stepped light
    float translucency;
    float edge;             // above 0: lit from its nearest air, fading inwards
    float emission;         // multiplies the instance colour
    float4 shadow_tint;     // albedo multiplier where the light is low
    float4 light_tint;      // ... and where it is high
    float4 outline;         // rgb; a = width in final pixels, 0 for none
};

StructuredBuffer<Material> materials;

// The baked atlas's blue channel holds the distance in from the edge, in
// local units, over this range.
static const float BAKED_DISTANCE_RANGE = 16.0;
