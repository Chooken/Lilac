// The engine's attributes.
[__AttributeUsage(_AttributeTargets.Var)]
struct LinearAttribute {};

[__AttributeUsage(_AttributeTargets.Var)]
struct DefaultAttribute { float value; };

[__AttributeUsage(_AttributeTargets.Function)]
struct BlendAttribute { string mode; };

[__AttributeUsage(_AttributeTargets.Function)]
struct CullAttribute { string mode; };

struct Camera {
    float2 position;
    float zoom;
    float time;
};
