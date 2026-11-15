//# data
// Curve data shared by the fragment shaders. One set of buffers holds every
// loaded shape: SDL_GPU has no bindless, so an instance selects its shape by
// index.
struct Curve {
    float2 p0;
    float2 p1;
    float2 p2;
};

struct Band {
    uint first;
    uint count;
};

struct Shape {
    float2 origin;
    float2 band_scale;
    uint first_h;
    uint first_v;
    uint count_h;
    uint count_v;
    float2 atlas_origin;    // atlas uv of `origin`
    float2 atlas_scale;     // atlas uv per local unit
};

StructuredBuffer<Shape> shapes;
StructuredBuffer<Band> bands;
StructuredBuffer<uint> refs;
StructuredBuffer<Curve> curves;

__exported import material;

// Which roots of the quadratic count, from the signs of the control points'
// y (or x) values: bit 0 for the first root, bit 8 for the second. The
// classification is Lengyel's (Slug, MIT or Apache-2.0).
uint root_code(float y1, float y2, float y3) {
    uint shift = (y1 < 0.0 ? 1u : 0u) | (y2 < 0.0 ? 2u : 0u) | (y3 < 0.0 ? 4u : 0u);
    return (0x2E74u >> shift) & 0x0101u;
}

// The x of each place the curve crosses y = 0.
float2 solve_horizontal(float2 p1, float2 p2, float2 p3) {
    float2 a = p1 - p2 * 2.0 + p3;
    float2 b = p1 - p2;
    float t1, t2;
    if (abs(a.y) < 1.0 / 65536.0) {
        t1 = p1.y * 0.5 / b.y;
        t2 = t1;
    } else {
        float d = sqrt(max(b.y * b.y - a.y * p1.y, 0.0));
        float ra = 1.0 / a.y;
        t1 = (b.y - d) * ra;
        t2 = (b.y + d) * ra;
    }
    return float2((a.x * t1 - b.x * 2.0) * t1 + p1.x, (a.x * t2 - b.x * 2.0) * t2 + p1.x);
}

// The y of each place the curve crosses x = 0.
float2 solve_vertical(float2 p1, float2 p2, float2 p3) {
    float2 a = p1 - p2 * 2.0 + p3;
    float2 b = p1 - p2;
    float t1, t2;
    if (abs(a.x) < 1.0 / 65536.0) {
        t1 = p1.x * 0.5 / b.x;
        t2 = t1;
    } else {
        float d = sqrt(max(b.x * b.x - a.x * p1.x, 0.0));
        float ra = 1.0 / a.x;
        t1 = (b.x - d) * ra;
        t2 = (b.x + d) * ra;
    }
    return float2((a.y * t1 - b.y * 2.0) * t1 + p1.y, (a.y * t2 - b.y * 2.0) * t2 + p1.y);
}

//# winding
// The winding number at `p`: one ray, no footprint. This is the G-buffer's
// inside test, a point sample like the rasterizer's own.
int winding_number(Shape shape, float2 p) {
    int index = clamp(int((p.y - shape.origin.y) * shape.band_scale.y), 0, int(shape.count_h) - 1);
    Band band = bands[shape.first_h + index];
    int winding = 0;
    for (uint i = 0; i < band.count; i++) {
        Curve c = curves[refs[band.first + i]];
        float2 p1 = c.p0 - p;
        float2 p2 = c.p1 - p;
        float2 p3 = c.p2 - p;
        if (max(max(p1.x, p2.x), p3.x) < 0.0) { break; }
        uint code = root_code(p1.y, p2.y, p3.y);
        if (code != 0u) {
            float2 x = solve_horizontal(p1, p2, p3);
            if ((code & 1u) != 0u && x.x > 0.0) { winding += 1; }
            if (code > 1u && x.y > 0.0) { winding -= 1; }
        }
    }
    return winding;
}

//# coverage
// Slug's two-ray coverage: the anti-aliased path, for 1x targets and text.
float coverage(Shape shape, float2 p, float2 units_per_pixel) {
    float2 pixels_per_unit = 1.0 / units_per_pixel;
    float xcov = 0.0, ycov = 0.0, xwgt = 0.0, ywgt = 0.0;

    int h = clamp(int((p.y - shape.origin.y) * shape.band_scale.y), 0, int(shape.count_h) - 1);
    Band band = bands[shape.first_h + h];
    for (uint i = 0; i < band.count; i++) {
        Curve c = curves[refs[band.first + i]];
        float2 p1 = c.p0 - p;
        float2 p2 = c.p1 - p;
        float2 p3 = c.p2 - p;
        if (max(max(p1.x, p2.x), p3.x) * pixels_per_unit.x < -0.5) { break; }
        uint code = root_code(p1.y, p2.y, p3.y);
        if (code != 0u) {
            float2 r = solve_horizontal(p1, p2, p3) * pixels_per_unit.x;
            if ((code & 1u) != 0u) {
                xcov += saturate(r.x + 0.5);
                xwgt = max(xwgt, saturate(1.0 - abs(r.x) * 2.0));
            }
            if (code > 1u) {
                xcov -= saturate(r.y + 0.5);
                xwgt = max(xwgt, saturate(1.0 - abs(r.y) * 2.0));
            }
        }
    }

    int v = clamp(int((p.x - shape.origin.x) * shape.band_scale.x), 0, int(shape.count_v) - 1);
    band = bands[shape.first_v + v];
    for (uint i = 0; i < band.count; i++) {
        Curve c = curves[refs[band.first + i]];
        float2 p1 = c.p0 - p;
        float2 p2 = c.p1 - p;
        float2 p3 = c.p2 - p;
        if (max(max(p1.y, p2.y), p3.y) * pixels_per_unit.y < -0.5) { break; }
        uint code = root_code(p1.x, p2.x, p3.x);
        if (code != 0u) {
            float2 r = solve_vertical(p1, p2, p3) * pixels_per_unit.y;
            if ((code & 1u) != 0u) {
                ycov -= saturate(r.x + 0.5);
                ywgt = max(ywgt, saturate(1.0 - abs(r.x) * 2.0));
            }
            if (code > 1u) {
                ycov += saturate(r.y + 0.5);
                ywgt = max(ywgt, saturate(1.0 - abs(r.y) * 2.0));
            }
        }
    }

    float weighted = abs(xcov * xwgt + ycov * ywgt) / max(xwgt + ywgt, 1.0 / 65536.0);
    return saturate(max(weighted, min(abs(xcov), abs(ycov))));
}
