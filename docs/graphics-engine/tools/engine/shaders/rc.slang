// Reading cascade 0, whose atlas holds four tiles of probes, one per direction.
import engine;

[Linear] Sampler2D<float4> cascade0;

static const float TAU = 6.283185307;

// One direction's radiance at `position` (domain pixels): hardware bilinear,
// kept inside its tile so it never blends with the next direction.
float3 cascade_direction(int j, float2 position, float2 probes, float spacing) {
    int2 tile = int2(j & 1, j >> 1);
    float2 c = clamp(position / spacing, float2(0.5, 0.5), probes - 0.5);
    float2 uv = (float2(tile) * probes + c) / (probes * 2.0);
    return cascade0.SampleLevel(uv, 0).rgb;
}

// The mean over all directions: how much light is here at all.
float3 fluence_at(float2 position, float2 probes, float spacing) {
    float3 sum = 0;
    for (int j = 0; j < 4; j++) {
        sum += cascade_direction(j, position, probes, spacing);
    }
    return sum * 0.25;
}

// The radiance a surface with normal `n` receives, normalised so a surface
// facing the camera (n = (0, 0, 1)) gets the mean. Each direction is lifted
// `elevation` out of the plane, so normals pointing at the viewer still see it.
float3 gather_at(float2 position, float3 n, float elevation, float2 probes, float spacing) {
    float ce = cos(elevation);
    float se = sin(elevation);
    float3 sum = 0;
    for (int j = 0; j < 4; j++) {
        float angle = (float(j) + 0.5) * TAU / 4.0;
        float3 l = float3(cos(angle) * ce, sin(angle) * ce, se);
        sum += cascade_direction(j, position, probes, spacing) * max(dot(n, l), 0.0);
    }
    return sum * 0.25 / se;
}
