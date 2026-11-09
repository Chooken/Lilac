# 15. From light to pixels

Everything so far has been linear light in floating point. The last two stages turn
it into bytes, and then get those bytes onto a screen that's much larger than the
picture without making it look bad.

## Bloom, tone curve, dither

Bloom simulates light spilling in a lens. The method is the now-standard one from
Jorge Jimenez: shrink the picture in a chain of half-size copies, then walk back up,
adding a blurred version of each smaller level to the next larger one.

```slang
// file: shaders/BloomDown.comp.slang
// A chain of half-size copies, each a small tent of the last.
struct BloomParams {
    float2 source_size;
};

ConstantBuffer<BloomParams> params;
Sampler2D<float4> source;
[format("rgba16f")] RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float2 uv = (float2(id.xy) * 2.0 + 1.0) / params.source_size;
    float2 p = 1.0 / params.source_size;
    float3 c = source.SampleLevel(uv + float2(-p.x, -p.y), 0).rgb
             + source.SampleLevel(uv + float2(p.x, -p.y), 0).rgb
             + source.SampleLevel(uv + float2(-p.x, p.y), 0).rgb
             + source.SampleLevel(uv + float2(p.x, p.y), 0).rgb;
    output[id.xy] = float4(c * 0.25, 1.0);
}
```

```slang
// file: shaders/BloomUp.comp.slang
// Back up the chain: this level plus a tent of the smaller one.
struct BloomUpParams {
    float2 size;
    float radius;
};

ConstantBuffer<BloomUpParams> params;
Sampler2D<float4> current;
Sampler2D<float4> smaller;
[format("rgba16f")] RWTexture2D<float4> output;

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float2 uv = (float2(id.xy) + 0.5) / params.size;
    float2 p = params.radius / params.size;
    float3 blurred = smaller.SampleLevel(uv + float2(-p.x, 0), 0).rgb
                   + smaller.SampleLevel(uv + float2(p.x, 0), 0).rgb
                   + smaller.SampleLevel(uv + float2(0, -p.y), 0).rgb
                   + smaller.SampleLevel(uv + float2(0, p.y), 0).rgb;
    float3 c = current.Load(int3(id.xy, 0)).rgb + blurred * 0.25;
    output[id.xy] = float4(c, 1.0);
}
```

Four levels is all a picture this small can use.

The tone curve maps unbounded light to the display's 0..1. It's Krzysztof Narkowicz's
fit of the ACES film curve, which handles highlights gracefully. Then gamma, then one
step that low-resolution rendering especially needs: **dither**. A big flat pixel
with an 8-bit colour next to one a single step away shows up as visible banding in
gradients like a sky. Interleaved gradient noise, at less than one 8-bit step, removes
it at no perceptible cost.

```slang
// file: shaders/Tonemap.comp.slang
// HDR to the screen's bytes: bloom, a filmic curve, and dither so the low
// resolution's big flat pixels do not band.
struct TonemapParams {
    float2 size;
    float exposure;
    float bloom_amount;
    float saturation;
};

ConstantBuffer<TonemapParams> params;
Sampler2D<float4> color;
Sampler2D<float4> bloom;
[format("rgba8")] RWTexture2D<float4> output;

float3 filmic(float3 x) {
    // Narkowicz's fit of the ACES curve.
    return saturate((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14));
}

float ign(float2 p) {
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

[shader("compute")]
[numthreads(8, 8, 1)]
void cs_main(uint3 id : SV_DispatchThreadID) {
    float3 c = color.Load(int3(id.xy, 0)).rgb;
    c += bloom.SampleLevel((float2(id.xy) + 0.5) / params.size, 0).rgb * params.bloom_amount;
    c = lerp(float3(dot(c, float3(0.3, 0.59, 0.11))), c, params.saturation);
    c = filmic(max(c, 0.0) * params.exposure);
    c = pow(c, 1.0 / 2.2);
    c += (ign(float2(id.xy)) - 0.5) / 255.0;
    output[id.xy] = float4(c, 1.0);
}
```

The pass holds the textures for the chain, and `Style` sets how much of each effect
is used.

```lilac
// file: src/Render/post.lilac
using Standard
using Standard.Collections
using SDL.C
using Gpu
using Shaders

BLOOM_LEVELS: Int => 4

size_of_texture: function (texture: Texture) Vec2 =>
    Vec2.of((texture.width as Uint).to_float32_rounded(), (texture.height as Uint).to_float32_rounded())

/// Bloom, tone curve, dither: `color` to `final`.
PostPass: structure {
    private {
        down: ref Program
        up: ref Program
        tonemap: ref Program
        chain_down: List[Texture]
        chain_up: List[Texture]
        final: Texture
    }

    new: function (tools: Tools) pass: PostPass {
        hdr: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT
        pass = PostPass {
            down = ref tools.library.compute("BloomDown.comp")
            up = ref tools.library.compute("BloomUp.comp")
            tonemap = ref tools.library.compute("Tonemap.comp")
            chain_down = List[Texture].new()
            chain_up = List[Texture].new()
            final = tools.target(SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM, FINAL_W, FINAL_H)
        }
        width: Int = FINAL_W / 2
        height: Int = FINAL_H / 2
        i: Int = 0
        loop if i < BLOOM_LEVELS {
            pass.chain_down.add(tools.target(hdr, width, height))
            pass.chain_up.add(tools.target(hdr, width, height))
            width /= 2
            height /= 2
            i += 1
        }
    }

    run: function (self, frame: ref Frame) nothing {
        tools: Tools = frame.tools
        style: Style = frame.lighting.style
        color: Texture = frame.board.texture("color")
        i: Int = 0
        loop if i < BLOOM_LEVELS {
            source: Texture = if i == 0 as Int then color else self.chain_down.read(i - 1)
            self.down.set[Vec2]("source_size", size_of_texture(source))
            self.down.texture("source", source, ref tools.linear)
            self.down.image("output", self.chain_down.read(i))
            self.down.dispatch(ref frame.cmd, self.chain_down.read(i).width, self.chain_down.read(i).height)
            i += 1
        }
        i = BLOOM_LEVELS - 2
        loop if i >= 0 {
            target: Texture = self.chain_up.read(i)
            smaller: Texture = if i == BLOOM_LEVELS - 2 then self.chain_down.read(i + 1) else self.chain_up.read(i + 1)
            self.up.set[Vec2]("size", size_of_texture(target))
            self.up.set[Float32]("radius", 1.0)
            self.up.texture("current", self.chain_down.read(i), ref tools.nearest)
            self.up.texture("smaller", smaller, ref tools.linear)
            self.up.image("output", target)
            self.up.dispatch(ref frame.cmd, target.width, target.height)
            i -= 1
        }
        self.tonemap.set[Vec2]("size", size_of_texture(self.final))
        self.tonemap.set[Float32]("exposure", style.exposure)
        self.tonemap.set[Float32]("bloom_amount", style.bloom)
        self.tonemap.set[Float32]("saturation", style.saturation)
        self.tonemap.texture("color", color, ref tools.nearest)
        self.tonemap.texture("bloom", self.chain_up.read(0), ref tools.linear)
        self.tonemap.image("output", self.final)
        self.tonemap.dispatch(ref frame.cmd, self.final.width, self.final.height)
        frame.board.publish("final", self.final)
    }
}
```

The final texture is what the rest of the program calls the picture. The renderer's
`picture()` reads it from the board.

## All the passes together

With every pass written, here's the standard frame. A game that wants a different
frame builds its own list instead of calling this, or calls this and changes it.

```lilac
// file: src/Render/renderer.lilac
/// The engine's frame, in order. Each step is an object of its own: add
/// only the ones a game wants, or put others between them.
add_standard_passes: function (renderer: ref Renderer, tools: Tools) nothing {
    renderer.add[GBufferPass]("g-buffer", GBufferPass.new(tools))
    renderer.add[LightFieldPass]("light field", LightFieldPass.new(tools, LightSettings.DEFAULT))
    renderer.add[SkyPass]("sky", SkyPass.new(tools))
    renderer.add[CloudsPass]("clouds", CloudsPass.new(tools, CloudSettings.DEFAULT))
    renderer.add[ShadePass]("shade", ShadePass.new(tools, ShadeSettings.DEFAULT))
    renderer.add[FogPass]("fog", FogPass.new(tools, FogSettings.DEFAULT))
    renderer.add[WaterPass]("water", WaterPass.new(tools))
    renderer.add[PostPass]("post", PostPass.new(tools))
}
```

## Presenting

A 384×216 picture has to fill a 1920×1080 or 2560×1440 screen, and how you do that
matters more than you'd think.

**Scale by whole numbers.** A non-integer scale makes some pixels wider than others, so
any moving pattern shimmers. A 1920×1080 screen is exactly 5×. A 2560×1440 screen is
6.67×, so it uses 6× and letterboxes. A Steam Deck at 1280×800 is 3×.

**Use nearest-neighbour.** A linear filter would smear each pixel into its neighbours,
giving up the crispness you paid for.

**Snap the camera, and scroll smoothly anyway.** If the camera moves by fractions of a
pixel, every pass recomputes slightly different results and edges shimmer. So the
frame is always drawn at a whole-pixel camera position. That alone would make
slow scrolling judder, one big pixel at a time, at the 5× scale. The fix is the extra
one-pixel margin that was reserved in chapter 8:

1. Round the camera down to a whole pixel, and remember the fraction.
2. Render the picture with one extra pixel on each side.
3. Upscale it to a texture of `scale` times its size, using nearest-neighbour.
4. Copy a window of that texture to the screen, offset by `fraction * scale` *screen*
   pixels.

The camera now moves in steps of one screen pixel rather than one big pixel, with
nothing recomputed. Slow pans look perfectly smooth, and the picture is still stable.

```lilac
// file: src/Render/present.lilac
using Standard
using Standard.C
using SDL.C
using Gpu

/// Puts the finished picture on a window: a whole-number scale, letterboxed,
/// and moved by the camera's fraction of a pixel, so slow scrolling is smooth
/// although the picture only ever moves by whole pixels.
Presenter: structure {
    window: ref SDL_Window
    device: ref SDL_GPUDevice
    scale: Uint32
    upscaled: Texture

    create: function (tools: Tools, window: ref SDL_Window) presenter: Presenter {
        if not SDL_ClaimWindowForGPUDevice(ref tools.device, ref window) {
            die("SDL_ClaimWindowForGPUDevice")
        }
        presenter = Presenter {
            window = ref window
            device = ref tools.device
            scale = 0
            upscaled = zeroed[Texture]()
        }
    }

    /// Acquires the swapchain, so call it after the frame's passes and just
    /// before submitting. `fraction` is what `snap_camera` left over.
    present: function (self, cmd: ref SDL_GPUCommandBuffer, picture: Texture, fraction: Vec2) nothing {
        slot: CPointer[SDL_GPUTexture] = zeroed[CPointer[SDL_GPUTexture]]()
        width: Uint32 = 0
        height: Uint32 = 0
        if not SDL_WaitAndAcquireGPUSwapchainTexture(ref cmd, ref self.window, ref slot, ref width, ref height) {
            die("SDL_WaitAndAcquireGPUSwapchainTexture")
        }
        if is_null[SDL_GPUTexture](ref slot.address) {
            return  // minimized
        }
        scale: Uint32 = (width / to_u32(VIEW_W)).min(height / to_u32(VIEW_H)).max(1)
        if scale != self.scale {
            self.resize(scale)
        }

        // Nearest-neighbour up to the whole picture, margin included...
        up: SDL_GPUBlitInfo = zeroed[SDL_GPUBlitInfo]()
        up.source = whole_region(picture)
        up.destination = whole_region(self.upscaled)
        up.filter = SDL_GPU_FILTER_NEAREST
        up.load_op = SDL_GPU_LOADOP_DONT_CARE
        SDL_BlitGPUTexture(ref cmd, ref up)

        // ...then a window of it, one screen pixel at a time.
        view_w: Uint32 = to_u32(VIEW_W) * scale
        view_h: Uint32 = to_u32(VIEW_H) * scale
        margin: Uint32 = to_u32(MARGIN) * scale
        shift_x: Uint32 = (fraction.x * (scale as Uint).to_float32_rounded()).to_int_truncated().to_uint32_wrapping()
        shift_y: Uint32 = (fraction.y * (scale as Uint).to_float32_rounded()).to_int_truncated().to_uint32_wrapping()
        out: SDL_GPUBlitInfo = zeroed[SDL_GPUBlitInfo]()
        out.source = SDL_GPUBlitRegion { texture = ref self.upscaled.handle, mip_level = 0, layer_or_depth_plane = 0, x = margin + shift_x, y = margin + shift_y, w = view_w, h = view_h }
        out.destination = SDL_GPUBlitRegion { texture = ref slot.address, mip_level = 0, layer_or_depth_plane = 0, x = (width - view_w) / 2, y = (height - view_h) / 2, w = view_w, h = view_h }
        out.filter = SDL_GPU_FILTER_NEAREST
        out.load_op = SDL_GPU_LOADOP_CLEAR
        SDL_BlitGPUTexture(ref cmd, ref out)
    }

    release: function (self) nothing {
        if self.scale != 0 as Uint32 {
            SDL_ReleaseGPUTexture(ref self.device, ref self.upscaled.handle)
        }
    }

    private {
        resize: function (self, scale: Uint32) nothing {
            if self.scale != 0 as Uint32 {
                SDL_ReleaseGPUTexture(ref self.device, ref self.upscaled.handle)
            }
            self.scale = scale
            self.upscaled = Texture.create(ref self.device, SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM, SDL_GPU_TEXTUREUSAGE_SAMPLER.union(SDL_GPU_TEXTUREUSAGE_COLOR_TARGET), to_u32(FINAL_W) * scale, to_u32(FINAL_H) * scale)
        }
    }
}
```

```lilac
// file: src/Render/present.lilac
whole_region: function (texture: Texture) SDL_GPUBlitRegion =>
    SDL_GPUBlitRegion { texture = ref texture.handle, mip_level = 0, layer_or_depth_plane = 0, x = 0, y = 0, w = texture.width, h = texture.height }

/// The camera snapped to whole world pixels, and what snapping took off.
Snapped: structure {
    camera: Vec2
    fraction: Vec2
}

snap_camera: function (camera: Vec2) snapped: Snapped {
    whole: Vec2 = Vec2.of(camera.x.floor(), camera.y.floor())
    snapped = Snapped { camera = whole, fraction = camera - whole }
}
```

The swapchain's size is checked at every frame, so resizing the window changes the
whole-number scale correctly. A minimized window gives a null texture, handled at the
top.

`present` has to come after every pass has been recorded and just before the submit,
because acquiring the swapchain may wait for vsync, and you want that wait to be
against as little work as possible.

## A last check

At this point you have a whole frame, and a good moment to look at what it costs on
the integrated GPU (at scale 2, in the realistic style):

| Pass | ms |
| --- | --- |
| g-buffer | 0.72 |
| light field | 9.91 |
| sky | 0.07 |
| clouds | 1.05 |
| shade | 0.49 |
| fog | 0.74 |
| water | 0.19 |
| post | 0.10 |
| **Whole frame** | **12.4 to 13.3** |

On the RTX 4070 SUPER, the same frame takes about 0.45 ms.

That's about 13 ms on a low-end integrated GPU, which is under a 16.6 ms frame with
everything on. The light field is three quarters of it, and chapter 10 lists how to
reduce it.
