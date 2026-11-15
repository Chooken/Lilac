# 22. A game

All the pieces exist, and chapter 15 tied them together into the one object a
game holds. This chapter writes a small game over it: the test scene whose
pictures you've been looking at, a flight across the open world, and a custom
pass the engine has never heard of.

The game is the demo project from chapter 16, and it never names SDL or
Slang. It holds an `Engine`, `Texture`s, `Buffer`s and `Frame`s, and asks
`engine.input()` what the player is doing.

## A scene

The test scene is programmer art, and is here as an example of how to use the book. It
creates shapes (each with a normal style), then lays out instances. Occluders go first,
and everything else after, as the renderer expects. The rest of this function shows
walls, a facet, parallax backdrops, a tree, and a walk along the ground placing grass.

<<< demo/src/scene.lilac#scene >>>

The arm's bones are computed every frame, and written into the scene's bone buffer
through the frame.

<<< demo/src/scene.lilac#pose >>>

## A game

Here's a game, as far as the engine is concerned: an object that owns its scene and asks
the engine to show it. This replaces the placeholder from chapter 16.

<<< demo/src/main.lilac#uses,demo replace >>>

`capture` renders the frame 24 times before reading it back, so that the bounced light can
settle. In a running game that's invisible, and in a screenshot it's the difference
between the right brightness and too dark.

<<< demo/src/main.lilac#capture >>>

<<< demo/src/main.lilac#pond >>>

## A pass the engine has never heard of

This is what modularity buys you. The game adds a vignette, which reads `color`, darkens
the corners and publishes `color`. Nothing else needs to change.

<<< demo/src/main.lilac#custom-pass >>>

<<< shaders/Vignette.slang >>>

Here's the part that matters: `render_variations`, below, takes passes away and adds one
in, on a running engine, with no engine change.

![With clouds off](images/without_clouds.png)

*Clouds disabled. `background` is just the sky, and the shade pass doesn't know.*

![With fog and water off](images/without_fog_or_water.png)

*Fog and water disabled. The post pass reads what shade published.*

![With a vignette](images/with_vignette.png)

*The game's own pass, added before `post`, at a strength the game changed afterwards
through the `ref` that `add_before` gave back.*

<<< demo/src/main.lilac#runs >>>

Each mode is an environment variable, because native Windows programs have no
command-line arguments.

<<< demo/src/main.lilac#main >>>

## The open world demo

The second demo has what a streamed game needs: a permanent book of props, and a source
of chunks.

<<< demo/src/open_world_demo.lilac#uses,props >>>

`TestWorld` is a `ChunkSource`, built from one function of the chunk's key. `load` runs on
a worker thread. It only reads `props` and the clutter rules, which don't change, and
creates its own output.

<<< demo/src/open_world_demo.lilac#generator >>>

<<< demo/src/open_world_demo.lilac#furnish >>>

<<< demo/src/open_world_demo.lilac#rules >>>

And a flight across it, with a report at the end.

<<< demo/src/open_world_demo.lilac#run >>>

The flight ends by saving a picture centred on a chunk boundary, which is the seam
picture in chapter 18.

## Running everything

The engine's own project needs no program any more. Its `main` stays, empty,
so that it builds, and so `lilac test` there runs the library's tests. This
replaces the first light of chapter 1:

<<< src/main.lilac replace >>>

The demo runs from the engine's folder, where `shaders/` and `assets/` are.
The headless modes render pictures and print timings. They need no window,
so they run fine in a test script.

```bash
(cd demo && lilac build)
```

```bash
cp slang*.dll demo/build/debug/ && demo/build/debug/waffle-demo
```

To run it in a window, painted, for five seconds (Escape quits early):

```bash
ENGINE_WINDOW=1 demo/build/debug/waffle-demo
```

For the open-world flight:

```bash
ENGINE_OPEN_WORLD=1 demo/build/debug/waffle-demo
```

Add `ENGINE_LOW_POWER=1` to that to ask for the integrated GPU.

## No SDL in the game

That the game names no SDL is a rule, not a habit, and a script keeps it:

```bash
python -I tools/check_public.py
```

It reads every file of the library and fails on any public declaration, or
`using`, that mentions `SDL` or `Slang`. Function bodies are Waffle's
business, and `private` blocks are reached only from inside Waffle, so
neither counts. A game that compiles against the library cannot name what
the script let through, because nothing it let through names SDL.

## Shipping

The first Debug run cooks the shaders to `assets/shaders`, and every Debug
compile after it cooks again. Then:

```bash
(cd demo && lilac build --release)
```

Put two things in a folder: the executable from `demo/build/release`, and the
`assets` folder. That's a complete game: one executable that imports only
Windows' own libraries, with SDL linked in and no Slang and no C runtime.
Every picture from the default run comes out byte-for-byte the same in
Release as in Debug.

A Debug build cooks every shader it compiles, so the cooked files are never
older than the last Debug run. `COOKED_VERSION` guards the format, and a
Release build of an engine whose format changed refuses old files with a
message saying to run Debug once.
