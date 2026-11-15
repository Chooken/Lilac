# 19. Procedural clutter

What makes a world feel lived-in is an accumulation of unimportant things: grass at the
foot of a wall, leaves, stones, litter by a bin. Nobody should have to place all of it by
hand, and that's the point of what Rockstar and others have described: a rule-driven
system fills in the fine detail, and artists control the rules rather than each object.

The design here has one hard requirement: **the result must be a pure function of where
it is.** The world is streamed, so a chunk may be generated many times, in any order, or
on any thread. If the grass at a spot depended on which chunk happened to load first,
it would change when you walked away and came back.

## Rules

A rule says what grows, how much, and where it's allowed.

<<< src/Waffle/World/clutter.lilac#uses,rule >>>

## Randomness from position

Each choice gets its own random generator, seeded by hashing where it is: the chunk, the
curve within that chunk, the rule, and a cell along the curve. `Standard.Hash.Wyhash`
is a good, fast hash in the standard library. Hashing a five-field structure takes a few
nanoseconds.

<<< src/Waffle/World/clutter.lilac#seed >>>

Notice what this rules out: a single generator shared through the whole scatter. There,
adding a rule, or changing a curve in one place, would shift every random number after it,
and the whole world's grass would change. With this scheme, a change stays local.

## Walking the ground

The scatter walks each curve of the ground's outline, and for each rule, each cell along
it:

<<< src/Waffle/World/clutter.lilac#clutter >>>

A *cell* is one spacing's worth of distance along the curve. Spacing is meant in world
units, and a quadratic's parameter isn't uniform in distance, so a small table of
accumulated lengths converts between them. The candidate's place within its cell is
random, and that's what stops the result from looking like a row.

<<< src/Waffle/World/clutter.lilac#along >>>

## Placing one thing

Each candidate is tested against the rule, then gets a random size, lean and colour.
The instance is rotated to follow the ground's slope, and sunk slightly into it so that
it doesn't float on an uneven surface.

<<< src/Waffle/World/clutter.lilac#place >>>

`keep_clear` is the artist's control: rectangles nothing grows in, for paths, buildings
and set pieces. In a real game those would come from level data.

Only the *top* of the ground should grow anything, not its sides or its underside. Rather
than rely on winding direction or a surface-normal convention, this asks the question
directly, using the CPU winding test from chapter 5. Is there air just above this point,
and solid just below?

<<< src/Waffle/World/clutter.lilac#helpers >>>

<<< src/Waffle/World/clutter.lilac#arc >>>

## Tests

These pin down the properties that matter: the same result in any order, the placement
actually being on the ground, and the keep-clear zones and the undersides being
respected.

<<< src/Waffle/World/clutter.lilac#tests >>>

## Scaling this up

Everything here runs on the CPU, on the worker that's loading the chunk. It's the right
place for 2D clutter, where a chunk has a few hundred items. The work is included in the
chunk's load and costs the main thread nothing.

A larger system might want these additions:

**Rule priority and masks.** Have rules look at something other than the ground: distance
from water, whether it's under a roof, and the biome. Pass a small `Surroundings` value to
`place`.

**Clusters.** Natural things grow in groups. Add a low-frequency noise (seeded in world
space) that modulates `chance`, so density varies in patches instead of being uniform.

**Interaction.** Grass that bends as a character passes could be a small vertex-shader
displacement, driven by a list of nearby characters.

**Town trash.** Same machinery, different rules: tight spacing at the foot of a wall, a
small chance of a bin, and a rule tied to a building's footprint rather than the ground's
curve.

GPU-based placement, as used for vast 3D forests, solves a problem this engine doesn't
have. A chunk of grass is a few hundred instances per 480 pixels, a job the CPU finishes
in microseconds.
