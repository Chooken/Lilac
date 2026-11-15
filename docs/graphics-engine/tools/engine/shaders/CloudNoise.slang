// A tiling volume of noise: r holds billowy shapes, g finer detail.
import engine;

struct CloudNoiseParams {
    int size;
};

ConstantBuffer<CloudNoiseParams> params;
[format("rgba8")] RWTexture3D<float4> output;

float3 hash3(int3 p) {
    float3 q = float3(float(p.x), float(p.y), float(p.z));
    return frac(sin(float3(dot(q, float3(127.1, 311.7, 74.7)),
                           dot(q, float3(269.5, 183.3, 246.1)),
                           dot(q, float3(113.5, 271.9, 124.6)))) * 43758.5453);
}

int3 wrap(int3 p, int period) {
    return ((p % period) + period) % period;
}

// Distance to the nearest of one random point per cell, 0 at a point.
float worley(float3 uvw, int period) {
    float3 p = uvw * float(period);
    int3 cell = int3(floor(p));
    float best = 1.0;
    for (int z = -1; z <= 1; z++) {
        for (int y = -1; y <= 1; y++) {
            for (int x = -1; x <= 1; x++) {
                int3 at = cell + int3(x, y, z);
                float3 point = float3(at) + hash3(wrap(at, period));
                best = min(best, length(point - p));
            }
        }
    }
    return saturate(best);
}

float value_noise(float3 uvw, int period) {
    float3 p = uvw * float(period);
    int3 i = int3(floor(p));
    float3 f = p - floor(p);
    float3 u = f * f * (3.0 - 2.0 * f);
    float sum = 0.0;
    for (int z = 0; z < 2; z++) {
        for (int y = 0; y < 2; y++) {
            for (int x = 0; x < 2; x++) {
                float wx = x == 0 ? 1.0 - u.x : u.x;
                float wy = y == 0 ? 1.0 - u.y : u.y;
                float wz = z == 0 ? 1.0 - u.z : u.z;
                sum += hash3(wrap(i + int3(x, y, z), period)).x * wx * wy * wz;
            }
        }
    }
    return sum;
}

float value_fbm(float3 uvw, int period) {
    return value_noise(uvw, period) * 0.55
         + value_noise(uvw, period * 2) * 0.3
         + value_noise(uvw, period * 4) * 0.15;
}

float worley_fbm(float3 uvw, int period) {
    return (1.0 - worley(uvw, period)) * 0.625
         + (1.0 - worley(uvw, period * 2)) * 0.25
         + (1.0 - worley(uvw, period * 4)) * 0.125;
}

[shader("compute")]
[numthreads(4, 4, 4)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float3 uvw = (float3(id) + 0.5) / float(params.size);
    float low = value_fbm(uvw, 4);
    float billows = worley_fbm(uvw, 4);
    // Worley carves the soft noise into billows.
    float shape = saturate((low - (1.0 - billows) * 0.6) / 0.4 + 0.25);
    float detail = worley_fbm(uvw, 12);
    output[id] = float4(shape, detail, 0.0, 1.0);
}
