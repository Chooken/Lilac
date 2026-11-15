# 15. From light to pixels, and the engine object

Everything so far has been linear light in floating point. The last two stages turn
it into bytes, and then get those bytes onto a screen that's much larger than the
picture without making it look bad. With a window to show it in, the chapter ends with
the one object a game holds, and the input it reads.

## Bloom, tone curve, dither

Bloom simulates light spilling in a lens. The method is the now-standard one from
Jorge Jimenez: shrink the picture in a chain of half-size copies, then walk back up,
adding a blurred version of each smaller level to the next larger one.

<<< shaders/BloomDown.slang >>>

<<< shaders/BloomUp.slang >>>

Four levels is all a picture this small can use.

The tone curve maps unbounded light to the display's 0..1. It's Krzysztof Narkowicz's
fit of the ACES film curve, which handles highlights gracefully. Then gamma, then one
step that low-resolution rendering especially needs: **dither**. A big flat pixel
with an 8-bit colour next to one a single step away shows up as visible banding in
gradients like a sky. Interleaved gradient noise, at less than one 8-bit step, removes
it at no perceptible cost.

<<< shaders/Tonemap.slang >>>

The pass holds the textures for the chain, and `Style` sets how much of each effect
is used.

<<< src/Waffle/Render/post.lilac#uses,pass >>>

The final texture is what the rest of the program calls the picture. The renderer's
`picture()` reads it from the board.

## All the passes together

With every pass written, here's the standard frame. A game that wants a different
frame builds its own list instead of calling this, or calls this and changes it.

<<< src/Waffle/Render/renderer.lilac#standard >>>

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

<<< src/Waffle/present.lilac#presenter >>>

<<< src/Waffle/present.lilac#snap >>>

The swapchain's size is checked at every frame, so resizing the window changes the
whole-number scale correctly. A minimized window gives a null texture, handled at the
top.

`present` has to come after every pass has been recorded and just before the submit,
because acquiring the swapchain may wait for vsync, and you want that wait to be
against as little work as possible.

## The engine object

All the passes exist, and the picture can reach a window. What's left is the
one object a game holds. `Engine` does what's tedious and has to be done in a
specific order: starting SDL, creating the device, opening a window,
building the passes, reading the window's events, tearing it all down again.

<<< src/Waffle/engine.lilac#uses,settings,engine >>>

The private fields are everything SDL. A game holds an `Engine` and sees
`tools`, `renderer` and the methods, and nothing it could call SDL through.
The field order matters at the end: fields are dropped in order, so `sdl`
comes last, and SDL quits after everything made from it.

Starting up means starting SDL's subsystems, then asking for a device that
accepts the shader formats we can provide. The shader library goes on the
heap, since `Tools` and every pass point at it. A `Presenter` exists only if
there's a window, so the same code can run headless for tests and capture.

<<< src/Waffle/engine.lilac#start >>>

And the frame's public face. **The game calls the engine, and the engine
never calls the game.** There are no callbacks, no inheritance, no virtual
`update()`. The game has a loop that decides what to do:

```lilac
loop if engine.next_frame() {
    frame: Frame = engine.begin(ref scene)
    scene.bones.write(ref frame, poses)
    engine.show(@move(frame), camera, time, lighting, water)
}
```

`begin` gives the frame, pointed at the scene, so the game can write what
changed into its buffers. `show` takes it back, renders the passes into it,
presents and submits. A frame is move-only, so a game cannot show one twice
or keep writing to one it has shown.

<<< src/Waffle/engine.lilac#frame >>>

Tear-down runs in `@on_drop`, in the only order that works: wait for the
GPU, then let the fields go, the device after everything that uses it.
Because it's a hook, you can't forget to do it.

<<< src/Waffle/engine.lilac#drop >>>

## Input

`next_frame` hands every window event to an `Input`, and a game asks it what
the player is doing. Its names are the engine's, with SDL's numbers as
tags: a game says `.W` and `.South`, and never sees a scancode.

Keys are named by their place on the keyboard, not by what is printed on
them, which is what movement keys want: `.W` is the key above `.S` on every
layout.

<details>
<summary>The keys</summary>

<<< src/Waffle/key.lilac >>>

</details>

<<< src/Waffle/mouse_button.lilac >>>

<<< src/Waffle/gamepad_button.lilac >>>

<<< src/Waffle/gamepad_axis.lilac >>>

Every key, mouse button and gamepad button has three answers: whether it is
held now, and whether it went down or came up this frame. A gamepad is
opened when it is plugged in and numbered from 0 in the order the pads
arrived.

<<< src/Waffle/input.lilac >>>

`handle` and `start_frame` are private, so only the engine feeds it. The
tests feed it SDL's events by hand, and check that the engine's names are
SDL's numbers:

<<< src/Waffle/input_tests.lilac >>>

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
