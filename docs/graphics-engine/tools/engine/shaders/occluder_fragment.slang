// What light sees: solid or not, what it emits, what colour it bounces.
__exported import sprite_vertex;
__exported import curves;

struct Occluder {
    float4 emission : SV_Target0;   // rgb, a = 1 where solid
    float4 albedo : SV_Target1;
};

Occluder write_occluder(VsOut input) {
    if (winding_number(shapes[input.shape], input.local) == 0) {
        discard;
    }
    Material material = materials[input.material];
    Occluder o;
    o.emission = float4(input.color.rgb * material.emission, 1.0);
    o.albedo = float4(input.color.rgb, 1.0);
    return o;
}
