// Jump flood, one pass at one step size.
import engine;

struct JfaParams {
    int2 size;
    int step;
};

ConstantBuffer<JfaParams> params;
Sampler2D<float2> seeds;
[format("rg32f")] RWTexture2D<float2> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float2 here = float2(id.xy) + 0.5;
    float2 best = seeds.Load(int3(id.xy, 0)).xy;
    float best_distance = dot(best - here, best - here);
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 at = int2(id.xy) + int2(x, y) * params.step;
            if (any(at < 0) || any(at >= params.size)) { continue; }
            float2 seed = seeds.Load(int3(at, 0)).xy;
            float d = dot(seed - here, seed - here);
            if (d < best_distance) {
                best_distance = d;
                best = seed;
            }
        }
    }
    output[id.xy] = best;
}
