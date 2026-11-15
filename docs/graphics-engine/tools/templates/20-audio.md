# 20. Audio that knows the world

You left audio to me, so here's the reasoning. A realistic sidescroller's sound has
the same job as its light: to make the place feel like a place. The expensive way is a
full acoustic simulation. The cheap way, flat stereo panning, wastes the fact that **the
engine already knows the shape of the world**, because the light field builds a distance
field of it every frame.

So the audio design is modest, and borrows that data:

| Effect | How it's done |
| --- | --- |
| A wall between you and a sound muffles it | March the line from listener to source through the distance field, close a low-pass filter by how much solid it crossed |
| A cave rings | Sample 16 directions, count how many meet something nearby, and feed that into an echo |
| Under the water, everything is muffled | Clamp every filter's cutoff |
| Places have ambience | Looping beds, crossfaded when the region changes |

Voices come from SDL_mixer 3, through the `SDL.Mixer` wrappers in
`libraries/SDL/Mixer` (`Mixer`, `Sound`, `Track`, `Group`), so there's no need
for a mixer of our own. As everywhere in Waffle, a game never sees them: it
names sounds by a string and positions by the world's coordinates.

> **This module has been compiled and its logic unit-tested, but it hasn't yet been run
> against SDL_mixer.** SDL_mixer was not built for the machine this was written on.
> Expect to spend a little time here the first time you link it.

## The sound field

Sound reads a copy of the distance field in main memory. A few frames old is fine for
ears.

<<< src/Waffle/Audio/audio.lilac#uses,field >>>

## Filters on the audio thread

A one-pole low-pass is the simplest filter there is: each output moves part of the way
from the last output to the new input. The fraction is `1 - exp(-2π * cutoff / rate)`.

The audio thread is a hard real-time context. The callback can't allocate, can't take a
lock, and can't panic, or the sound will glitch. The game thread communicates with it
through an atomic integer, the fraction times 65536, because atomics are integers.

`filter_voice` is an ordinary Lilac function. `SDL.Mixer`'s `set_filter` takes it as
a function value (`ref filter_voice`) with a pointer to the voice's filter, and calls it
from the audio thread through one `export`ed trampoline of its own, the C function
pointer SDL_mixer wants.

<<< src/Waffle/Audio/audio.lilac#filter >>>

## The echo

One feedback delay of about a quarter of a second is the cheapest reverb there is. It
runs once, on the mix of all the sound effects.

<<< src/Waffle/Audio/audio.lilac#echo >>>

## Voices and the engine

32 voices are created once and reused round-robin. They must never move, because the
audio thread holds pointers to their filters. That's why `reserve` is called before the
loop that fills the list: a `List` that grew would move its elements.

<<< src/Waffle/Audio/audio.lilac#voice >>>

<<< src/Waffle/Audio/audio.lilac#engine >>>

<<< src/Waffle/Audio/audio.lilac#audio-start >>>

`play_at` takes a name, a world position and a gain. It's the only call most of the game
needs.

<<< src/Waffle/Audio/audio.lilac#audio-play >>>

Once a frame, every playing voice is re-aimed, so a sound changes as the player walks
behind something.

<<< src/Waffle/Audio/audio.lilac#audio-update >>>

<<< src/Waffle/Audio/audio.lilac#aim >>>

<<< src/Waffle/Audio/audio.lilac#cutoff >>>

## Tests

The filter maths and the geometry can be tested without any audio device. These cover
what's most likely to go wrong silently.

<<< src/Waffle/Audio/audio.lilac#tests >>>

## Wiring it in

Build SDL_mixer as a static library the way chapter 1 builds SDL, and add it
to `link.args` after `SDL3-static.lib`. Nothing here is linked until the game
calls it, because dead-code removal drops an unused `AudioEngine` and the SDL
calls under it.

`AudioEngine.start(engine)` opens the default device through the engine's
SDL, so a game makes one after its `Engine`, and drops it before.

The sound field is filled from the distance field the light pass publishes. Queue a
readback every few frames, and when it's done, hand it over. Don't wait for it: keep the
`Readback` and read it once `is_ready` says its copy has finished. Early in a frame, before
the passes run, the board still holds the last frame's field:

```lilac
frame: Frame = engine.begin(ref scene)
if pending.is_none() {
    pending = .Some(frame.read_back(engine.renderer.published("sdf")))
    pending_origin = last_view.domain_origin()
}
engine.show(@move(frame), camera, time, lighting, water)

// Frames later, without waiting:
if pending.read() -> back: readonly Readback {
    if back.is_ready() {
        picture: Picture = back.wait()
        field.read_from(ref picture.pixels.get(0) as ref unknown as ref Float32, picture.width, picture.height, pending_origin)
        pending = .None
    }
}
audio.update(listener, is_underwater, field, seconds)
```

A `Picture`'s texels are 4 bytes each, and the field's are `Float32`s, so the cast
through `ref unknown` reads them as what they are.

Note that the `origin` passed has to be the domain origin of the frame the copy was made
in, and not the current one.

A last thought on music, which is outside the engine: a sidescroller's music reacts best
to where you are and what's happening. `set_bed` already crossfades looping tracks, and
a music system is the same thing with longer, tempo-synced loops.
