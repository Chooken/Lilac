# 18. An open world with no loading screens

The player should walk from one end of the game to the other and never see a
progress bar. The world is split into a grid of chunks, loaded on other threads,
always ahead of where the camera is going.

A few facts about this kind of game make it easier than it would be in 3D:

- The world is 2D. A chunk is a few kilobytes of curves, not gigabytes of textures.
- The player moves at a known, modest speed, so you can see the need coming seconds
  in advance.
- The art repeats. Props like grass, lamps and trees are in one book that's always
  loaded, and only what's unique to a place (mainly the ground) is per chunk.

The pieces are:

```text
Worker threads              Main thread                     GPU
ChunkSource.load(key)  -->  finished queue
                            pick nearest, one per frame --> fixed slot in the buffers
                            rebuild instance list      --> instance buffer
```

## Cutting the ground into chunks

The hardest problem here isn't the threading. It's that the ground is one long shape,
and each chunk needs its own piece of it that renders identically to the whole.

Remember how the inside test works: a ray from the pixel towards +x counts crossings.
So for a pixel inside a chunk's box:

- Anything to the **left** of the box can't be crossed by a ray going right. Drop it.
- Anything **above or below** the box can't be crossed by a horizontal ray that starts
  inside. Drop it.
- Anything inside the box stays, cut to the box's edges.
- Anything to the **right** of the box *is* crossed. Its exact shape doesn't matter,
  only the net count of crossings in each row. So replace it by straight vertical
  lines along the box's right edge, carrying the same net winding, and called **caps**.

A piece going up the rows and another coming back down over the same rows cancel out
and produce no cap at all.

First some math on one curve. A sub-curve of a quadratic between parameters a and b is
also a quadratic, and its middle control point is the blossom at (a, b). The cut
parameters come from the plain quadratic formula, written in the form that doesn't lose
precision by subtracting nearly equal numbers.

<<< src/Waffle/World/clip.lilac#uses,box >>>

<<< src/Waffle/World/clip.lilac#curve-math >>>

<<< src/Waffle/World/clip.lilac#clipper >>>

Cutting each curve at all four box edges means that between two cuts, a piece is entirely
on one side of each edge, so testing its midpoint tells you where the whole piece is.

<<< src/Waffle/World/clip.lilac#clip-add >>>

`finish` gathers all the rows where a cap starts or ends, then walks them, computing the
net winding of each span. Runs with the same net are joined into one line.

<<< src/Waffle/World/clip.lilac#clip-finish >>>

<<< src/Waffle/World/clip.lilac#clip-range >>>

There's something to verify here that's hard to get right by inspection, so the tests
are aggressive. They take outlines with holes and overlaps, clip them to boxes in various
positions, then compare the winding of the whole outline and the clipped outline at
thousands of random points.

<<< src/Waffle/World/clip.lilac#tests >>>

A note on the limits. The clipped outline only gives the right answer for rays heading
towards +x. That's what the G-buffer's `winding_number` does, but not `coverage`, whose
second ray runs along y.

## A chunk

<<< src/Waffle/World/chunk.lilac#uses,key >>>

<<< src/Waffle/World/chunk.lilac#data >>>

An instance's `shape` might mean a shape in the permanent props book, or one in the
chunk's own book. The top bit (`LOCAL_SHAPE`) marks the second kind.

The source of a chunk is the same interface pattern as `Pass`. A generator, a file loader
and a test harness are interchangeable.

<<< src/Waffle/World/chunk.lilac#source >>>

The file format is the arrays of a chunk's book, written out as they are. They're
C-layout structures of floats and integers, so this needs no encoding.

<<< src/Waffle/World/chunk.lilac#file >>>

<<< src/Waffle/World/chunk.lilac#files >>>

<<< src/Waffle/World/chunk.lilac#tests >>>

The `ChunkFiles` source treats a missing file as an empty chunk. Most of the world is
sky, and you shouldn't have to cook that.

## Loading on other threads

The streamer has two queues, each behind a `Sync.Mutex`: keys waiting to be loaded, and
finished chunks waiting to be collected. Worker threads sleep on a condition variable
until there's work.

<<< src/Waffle/World/streamer.lilac#uses,shared >>>

<<< src/Waffle/World/streamer.lilac#worker >>>

The important line is the comment: no lock is held during `load`. A worker takes a
key, releases the lock, does the slow part, and takes the other lock only long enough to
add the result. The main thread can never be held up by disk I/O.

<<< src/Waffle/World/streamer.lilac#streamer >>>

`@on_drop` makes shutdown correct by construction. The streamer signals, wakes everyone,
joins them all, and only then frees what the workers were reading.

Since workers really do run concurrently, the tests use real threads.

<<< src/Waffle/World/streamer.lilac#tests >>>

A source runs on worker threads, so it mustn't touch anything mutable that's shared, and
it mustn't touch the GPU. All it does is produce a `ChunkData`, which is plain lists.

## Slots on the GPU

Now a chunk has been loaded into main memory. It has to go to the GPU without the
main thread having to do anything expensive, and the design decision that makes this
simple is **fixed-size slots**.

The buffers are divided into identical slots, with room for a chunk's maximum number
of curves, refs, bands and shapes, and each slot owns a 512×512 cell of the normal atlas.
Every chunk fits every slot. There's no allocator, no fragmentation, and evicting a chunk
just means marking its slot as free.

<<< src/Waffle/World/world.lilac#uses,layout >>>

<<< src/Waffle/World/world.lilac#place >>>

A chunk's indices count from the start of its own book, because the worker doesn't know
which slot it will land in. So once a slot is chosen, the main thread adds the offsets:

<<< src/Waffle/World/world.lilac#relocate >>>

Chunks move through three stages:

<<< src/Waffle/World/world.lilac#states >>>

## The world object

<<< src/Waffle/World/world.lilac#world >>>

Creating a world allocates the slots and uploads the props book, which stays for good.

<<< src/Waffle/World/world.lilac#create >>>

And this is all that happens per frame. The sequence is the design:

1. Decide what's wanted: around the camera, and around where it'll be in 1.5 seconds.
2. Forget what's far behind.
3. Ask the workers for anything new.
4. Collect what the workers have finished.
5. Upload **at most one chunk**, the nearest to the camera. If ten finish at the same
   moment, they wait their turn in main memory, and no single frame pays for all of them.
6. If anything changed, rebuild the instance list.

<<< src/Waffle/World/world.lilac#update >>>

The rest is bookkeeping. Note the two reaches in `forget_far_chunks`. A chunk is requested
inside `LOAD_REACH` and kept until outside the larger `KEEP_REACH`, which stops a player
standing at a boundary from loading and evicting the same chunk over and over.

<<< src/Waffle/World/world.lilac#place-of >>>

<<< src/Waffle/World/world.lilac#choose >>>

<<< src/Waffle/World/world.lilac#forget >>>

<<< src/Waffle/World/world.lilac#request >>>

<<< src/Waffle/World/world.lilac#next-upload >>>

<<< src/Waffle/World/world.lilac#stage >>>

The instance list is rebuilt from what's resident, with the occluders from every slot
first, since the light pass draws just the first `occluder_count` instances.

<<< src/Waffle/World/world.lilac#instances >>>

<<< src/Waffle/World/world.lilac#lookups >>>

<<< src/Waffle/World/world.lilac#small >>>

<<< src/Waffle/World/world.lilac#tests >>>

## Normals across a seam

Baking a chunk's terrain against only its clipped outline would be a mistake. The
clipped outline has an edge at the chunk's boundary, and the distance field would see
this false edge and make a bright rim along every boundary.

So the generator hands the bake more than the chunk's curves: it first adds the whole
ridge, padded 64 units beyond the box. The chunk draws only the clipped curves, but its
bake reads the padded version, through `bake_from`. The normal at the edge of a chunk is
what it would have been if the chunk continued. The sample points of the ridge are at
multiples of 16, shared by every neighbour, so adjoining chunks really do cut the same
curves.

![A view across a chunk boundary](images/seam.png)

*The camera is centred on x = 480, exactly on the boundary between two chunks.*

## What it measures

A headless test flies the camera across the world at 8 units per frame, which is one
chunk per second at 60 frames per second, and faster than a player runs. It uses 2 worker
threads, in a Release build.

| | RTX 4070 SUPER | AMD integrated |
| --- | --- | --- |
| Frames without an upload: mean | 0.41 ms | 10.76 ms |
| Frames without an upload: worst | 1.80 ms | 12.10 ms |
| Frames with an upload: mean | 0.55 ms | 12.58 ms |
| Frames with an upload: worst | 0.80 ms | 14.81 ms |

Over 800 frames, 30 had an upload, and **a chunk in view was never missing**. An upload
costs about 1.8 ms on the integrated GPU, nearly all of it the normal bake.

An important caveat is that this flight is fed by a generator. Reading cooked files from
a real disk has different timing, though workers make that a matter of how far ahead you
load, not of hitches.

## What to add next

**A low-detail fallback.** If a chunk isn't ready when it comes into view, there's a hole.
With this much lead it didn't happen, but a teleport or a slow disk will do it. The usual
answer is a very coarse version of the whole world's ground that's always resident.

**Moving things.** Terrain per chunk is static. Characters and physics objects are
handled separately, and they'd be instances that don't belong to any chunk.

**More than one water body.** See chapter 14.

**Terrain you can edit** (digging, for example) would mean rebuilding a chunk's curves at
run time. The cost is reasonable, since one chunk's work is what a worker does anyway.
The hard part is a design question, what a dig looks like in a world of curves.
