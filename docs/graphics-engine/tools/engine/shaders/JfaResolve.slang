// Jump flood, last step: nearest seed to distance, in pixels.
import engine;

Sampler2D<float2> seeds;
[format("r32f")] RWTexture2D<float> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float2 here = float2(id.xy) + 0.5;
    float2 seed = seeds.Load(int3(id.xy, 0)).xy;
    output[id.xy] = length(seed - here);
}
