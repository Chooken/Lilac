// The attributes the engine reads. Every shader imports this.
//
// On a sampled texture (nearest and clamped to the edge without them):
//     [Linear] Sampler2D<float4> light;       filtered
//     [Repeat] / [Mirror]                     wrapping, or mirrored
// On a property:
//     [Default(0.5)] float strength;          used until something sets it
// On a vertex entry point:
//     [Cull("back")], [Topology("triangle_strip")]
// On a fragment entry point:
//     [Blend("alpha")], [DepthTest("less_equal")], [DepthWrite(false)]

[__AttributeUsage(_AttributeTargets.Var)]
public struct LinearAttribute {};

[__AttributeUsage(_AttributeTargets.Var)]
public struct RepeatAttribute {};

[__AttributeUsage(_AttributeTargets.Var)]
public struct MirrorAttribute {};

[__AttributeUsage(_AttributeTargets.Var)]
public struct DefaultAttribute { float value; };

[__AttributeUsage(_AttributeTargets.Function)]
public struct CullAttribute { string mode; };

[__AttributeUsage(_AttributeTargets.Function)]
public struct TopologyAttribute { string topology; };

[__AttributeUsage(_AttributeTargets.Function)]
public struct BlendAttribute { string mode; };

[__AttributeUsage(_AttributeTargets.Function)]
public struct DepthTestAttribute { string test; };

[__AttributeUsage(_AttributeTargets.Function)]
public struct DepthWriteAttribute { bool write; };
