// The G-buffer: a hard inside test per S-times pixel, a normal from the
// shape's baked atlas, a material from the table.
import engine;
__exported import sprite_vertex;
__exported import curves;

[Linear] Sampler2D<float4> normals;

struct GBuffer {
    float4 albedo : SV_Target0;     // rgb, a = 1 where something was drawn
    float2 normal : SV_Target1;     // x, y; z faces the camera
    float4 light : SV_Target2;      // emission, a = z
    float4 surface : SV_Target3;    // material / 255, outline, unused, occluder
};

GBuffer write_gbuffer(VsOut input) {
    Shape shape = shapes[input.shape];
    if (winding_number(shape, input.local) == 0) {
        discard;
    }
    Material material = materials[input.material];

    float2 uv = shape.atlas_origin + (input.local - shape.origin) * shape.atlas_scale;
    float4 sampled = normals.SampleLevel(uv, 0);
    float2 baked = sampled.xy * 2.0 - 1.0;
    float baked_z = sqrt(saturate(1.0 - dot(baked, baked)));

    // z in the world grows away from the camera; `front` faces it.
    float3 front = -cross(input.tangent, input.bitangent);
    float3 n = normalize(input.tangent * baked.x + input.bitangent * baked.y + front * baked_z);

    float pixels_in = sampled.b * BAKED_DISTANCE_RANGE * input.pixels_per_unit;
    float outline = pixels_in < material.outline.a ? 1.0 : 0.0;

    GBuffer o;
    o.albedo = float4(input.color.rgb, 1.0);
    o.normal = n.xy;
    o.light = float4(input.color.rgb * material.emission, input.z);
    o.surface = float4(float(input.material) / 255.0, outline, 0.0, float(input.flags & 1u));
    return o;
}
