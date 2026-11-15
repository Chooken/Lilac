RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uniform float strength) {
    output[id.xy] = float4(strength);
}
